use ambassador::delegatable_trait;
use field_trait::field_trait;
use rand::RngExt;
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use crate::audio::dj::config::{Order, Playback};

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
    #[serde(default)]
    last_before_reset: Option<Identity>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Played {
    identity: Identity,
    index: usize,
}

impl WeightedSelector {
    pub fn choose_weighted<'a, T: Weighted>(&mut self, items: &'a [T]) -> Option<&'a T> {
        self.choose(Playback::Single, Order::Weighted, items)
    }

    pub fn choose<'a, T: Weighted>(
        &mut self,
        playback: Playback,
        order: Order,
        items: &'a [T],
    ) -> Option<&'a T> {
        self.recent_history
            .retain(|played| items.iter().any(|item| item.identity() == played.identity));
        self.trim(items.len());
        let index = match (playback, order) {
            (Playback::Single, Order::Weighted) => self.choose_weighted_index(items, Self::penalty),
            (Playback::Single, order) => {
                let index = self.choose_unplayed(items, order);
                index.or_else(|| {
                    self.reset();
                    self.choose_unplayed(items, order)
                })
            }
            (Playback::All, order) => self.choose_unplayed(items, order),
        };
        index.map(|index| {
            self.recent_history.push_back(Played {
                identity: items[index].identity(),
                index,
            });
            self.last_before_reset = None;
            &items[index]
        })
    }

    fn reset(&mut self) {
        if let Some(last) = self.recent_history.back() {
            self.last_before_reset = Some(last.identity);
        } else {
            self.last_before_reset = None;
        }
        self.recent_history.clear();
    }

    fn choose_weighted_index<T: Weighted>(
        &mut self,
        items: &[T],
        history_factor: fn(&Self, Identity) -> f32,
    ) -> Option<usize> {
        let effective_weights: Vec<f32> = items
            .iter()
            .map(|item| item.weight() as f32 * history_factor(self, item.identity()))
            .collect();

        choose_index(&effective_weights)
    }

    pub fn played_count(&self) -> usize {
        self.recent_history.len()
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

    fn choose_unplayed<T: Weighted>(&mut self, items: &[T], order: Order) -> Option<usize> {
        match order {
            Order::Weighted => self.choose_weighted_index(items, Self::unplayed_factor),
            Order::Sequential => self.choose_sequential(items),
            Order::Shuffle => self.choose_shuffled(items),
        }
    }

    fn choose_sequential<T: Weighted>(&self, items: &[T]) -> Option<usize> {
        let next = self.last_index(items).map_or(0, |index| index + 1);
        (next < items.len()).then_some(next)
    }

    fn choose_shuffled<T: Weighted>(&self, items: &[T]) -> Option<usize> {
        let avoid_last = if items.len() < 2 {
            None
        } else {
            self.last_before_reset
        };
        let candidates: Vec<usize> = (0..items.len())
            .filter(|&index| {
                let identity = items[index].identity();
                !(avoid_last.is_some_and(|last| last == identity) || self.has_played(identity))
            })
            .collect();
        candidates.choose(&mut rand::rng()).copied()
    }

    fn trim(&mut self, item_count: usize) {
        let excess = self.recent_history.len().saturating_sub(item_count);
        self.recent_history.drain(..excess);
    }

    fn has_played(&self, identity: Identity) -> bool {
        self.recent_history
            .iter()
            .any(|recent| recent.identity == identity)
    }

    fn unplayed_factor(&self, identity: Identity) -> f32 {
        if self.has_played(identity) { 0.0 } else { 1.0 }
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
