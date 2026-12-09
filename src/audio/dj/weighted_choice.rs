use ambassador::delegatable_trait;
use field_trait::field_trait;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use crate::audio::dj::config::Order;

/// A weight an item contributes to weighted random selection.
#[delegatable_trait]
#[field_trait(Arc)]
pub trait Weighted {
    fn weight(&self) -> u32;
    /// Ignores the weight, so editing only an item's weight keeps its place
    /// in a selector's history.
    fn identity(&self) -> Identity;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Entries<T>(Arc<[T]>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> Deref for Entries<T> {
    type Target = Arc<[T]>;

    fn deref(&self) -> &Arc<[T]> {
        &self.0
    }
}

impl<T: garde::Validate> garde::Validate for Entries<T> {
    type Context = T::Context;

    fn validate_into(
        &self,
        ctx: &T::Context,
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        garde::Validate::validate_into(&*self.0, ctx, parent, report);
    }
}

#[field_trait]
pub trait WeightedPool<T: Weighted> {
    fn entries(&self) -> &Arc<[T]>;
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Identity(u64);

impl Identity {
    pub fn of(value: impl Hash) -> Self {
        let mut hasher = Fnv1a(0xcbf2_9ce4_8422_2325);
        value.hash(&mut hasher);
        Self(hasher.finish())
    }
}

struct Fnv1a(u64);

impl Hasher for Fnv1a {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// Picks an index at random in proportion to `weights`, or `None` when they
/// sum to zero.
fn choose_index(weights: &[f32]) -> Option<usize> {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }

    let roll = rand::rng().random::<f32>() * total;
    let mut cumulative = 0.0;
    let idx = weights
        .iter()
        .position(|weight| {
            cumulative += weight;
            roll < cumulative
        })
        .unwrap_or(weights.len() - 1);
    Some(idx)
}

/// Both orders share one history, so switching order keeps the place.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct WeightedSelector {
    recent_history: VecDeque<Played>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Played {
    identity: Identity,
    index: usize,
}

impl WeightedSelector {
    pub fn choose<'a, T: Weighted>(&mut self, order: Order, items: &'a [T]) -> Option<&'a T> {
        match order {
            Order::Weighted => self.choose_weighted(items),
            Order::Sequential | Order::Shuffle => self.choose_in_pass(order, items),
        }
    }

    fn choose_in_pass<'a, T: Weighted>(&mut self, order: Order, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            return None;
        }
        if order == Order::Shuffle {
            let identities: Vec<Identity> = items.iter().map(Weighted::identity).collect();
            self.recent_history
                .retain(|played| identities.contains(&played.identity));
        }
        if let Some(item) = self.choose_unplayed(order, items) {
            return Some(item);
        }
        let previous = self.recent_history.back().map(|played| played.identity);
        self.recent_history.clear();
        let index = self.choose_next(order, items, previous)?;
        Some(self.record_played(items, index))
    }

    fn choose_weighted<'a, T: Weighted>(&mut self, items: &'a [T]) -> Option<&'a T> {
        self.trim(items.len());
        let index = self.choose_weighted_index(items, Self::penalty)?;
        Some(&items[index])
    }

    fn choose_weighted_index<T: Weighted>(
        &mut self,
        items: &[T],
        history_factor: fn(&Self, Identity) -> f32,
    ) -> Option<usize> {
        let identities: Vec<Identity> = items.iter().map(Weighted::identity).collect();
        let effective_weights: Vec<f32> = items
            .iter()
            .zip(&identities)
            .map(|(item, &identity)| item.weight() as f32 * history_factor(self, identity))
            .collect();

        let index = choose_index(&effective_weights)?;
        self.recent_history.push_back(Played {
            identity: identities[index],
            index,
        });
        Some(index)
    }

    pub fn played_count(&self) -> usize {
        self.recent_history.len()
    }

    pub fn choose_unplayed<'a, T: Weighted>(
        &mut self,
        order: Order,
        items: &'a [T],
    ) -> Option<&'a T> {
        match order {
            Order::Weighted => {
                let index = self.choose_weighted_index(items, Self::unplayed_factor)?;
                Some(&items[index])
            }
            Order::Sequential | Order::Shuffle => {
                let index = self.choose_next(order, items, None)?;
                Some(self.record_played(items, index))
            }
        }
    }

    fn last_index<T: Weighted>(&self, items: &[T]) -> Option<usize> {
        self.recent_history.back().and_then(|last| {
            if items.get(last.index).map(Weighted::identity) == Some(last.identity) {
                Some(last.index)
            } else {
                items
                    .iter()
                    .position(|item| item.identity() == last.identity)
            }
        })
    }

    fn choose_next<T: Weighted>(
        &self,
        order: Order,
        items: &[T],
        avoid: Option<Identity>,
    ) -> Option<usize> {
        match order {
            Order::Sequential => {
                let next = self.last_index(items).map_or(0, |index| index + 1);
                (next < items.len()).then_some(next)
            }
            Order::Shuffle => {
                let mut candidates: Vec<usize> = (0..items.len())
                    .filter(|&index| self.unplayed_factor(items[index].identity()) > 0.0)
                    .collect();
                if candidates.len() >= 2 {
                    let allowed: Vec<usize> = candidates
                        .iter()
                        .copied()
                        .filter(|&index| Some(items[index].identity()) != avoid)
                        .collect();
                    if !allowed.is_empty() {
                        candidates = allowed;
                    }
                }
                let pick = choose_index(&vec![1.0; candidates.len()])?;
                Some(candidates[pick])
            }
            Order::Weighted => None,
        }
    }

    fn record_played<'a, T: Weighted>(&mut self, items: &'a [T], index: usize) -> &'a T {
        self.recent_history.push_back(Played {
            identity: items[index].identity(),
            index,
        });
        &items[index]
    }

    fn trim(&mut self, item_count: usize) {
        let excess = self.recent_history.len().saturating_sub(item_count);
        self.recent_history.drain(..excess);
    }

    fn unplayed_factor(&self, identity: Identity) -> f32 {
        if self
            .recent_history
            .iter()
            .any(|recent| recent.identity == identity)
        {
            0.0
        } else {
            1.0
        }
    }

    fn penalty(&self, identity: Identity) -> f32 {
        match self
            .recent_history
            .iter()
            .rposition(|recent| recent.identity == identity)
        {
            Some(history_idx) => 1.0 - (history_idx as f32 / self.recent_history.len() as f32),
            None => 1.0,
        }
    }
}
