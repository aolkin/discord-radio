use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error, is_valid_name};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::mem::discriminant;

pub const MAX_EFFECTS: usize = 16;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(dive)]
    pub sources: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[garde(length(max = MAX_EFFECTS), custom(valid_names), dive)]
    pub effects: BTreeMap<String, EffectEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(custom(chain_of(&self.effects)))]
    pub chain: Vec<String>,
}

fn valid_names(effects: &BTreeMap<String, EffectEntry>, _: &()) -> garde::Result {
    match effects.keys().find(|name| !is_valid_name(name)) {
        Some(name) => Err(garde::Error::new(format!(
            "effect name {name:?} may only contain letters, digits, '-' and '_'"
        ))),
        None => Ok(()),
    }
}

fn chain_of(
    effects: &BTreeMap<String, EffectEntry>,
) -> impl FnOnce(&Vec<String>, &()) -> garde::Result + '_ {
    move |chain, _| {
        let mut seen = HashSet::new();
        for name in chain {
            if !effects.contains_key(name) {
                return Err(garde::Error::new(format!("no effect named {name:?}")));
            }
            if !seen.insert(name) {
                return Err(garde::Error::new(format!(
                    "effect {name:?} appears more than once"
                )));
            }
        }
        Ok(())
    }
}

impl SignalParameters {
    pub fn chained(&self) -> impl Iterator<Item = &EffectEntry> {
        self.chain.iter().map(|name| &self.effects[name])
    }
}

#[derive(Debug, Deserialize)]
pub struct EffectEdit {
    index: usize,
    #[serde(flatten)]
    op: EffectOp,
}

#[derive(Debug, Deserialize)]
struct NamedEffect {
    name: String,
    #[serde(flatten)]
    entry: EffectEntry,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum EffectOp {
    Add(NamedEffect),
    SetParams(EffectEntry),
    Replace(NamedEffect),
    Remove,
}

impl EffectEdit {
    fn apply(self, preset: &mut SignalParameters) -> anyhow::Result<()> {
        let index = self.index;
        let chain = &mut preset.chain;
        let effects = &mut preset.effects;
        match self.op {
            EffectOp::Add(NamedEffect { name, entry }) => {
                if index > chain.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                effects.insert(name.clone(), entry);
                chain.insert(index, name);
            }
            EffectOp::SetParams(effect) => {
                let Some(current) = chain.get(index).and_then(|name| effects.get_mut(name)) else {
                    bail!("no effect at index {index}");
                };
                if discriminant(&current.params) != discriminant(&effect.params) {
                    bail!("effect {index} is a different kind");
                }
                *current = effect;
            }
            EffectOp::Replace(NamedEffect { name, entry }) => {
                if index > chain.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                effects.insert(name.clone(), entry);
                if index == chain.len() {
                    chain.push(name);
                } else {
                    let replaced = std::mem::replace(&mut chain[index], name);
                    if !chain.contains(&replaced) {
                        effects.remove(&replaced);
                    }
                }
            }
            EffectOp::Remove => {
                if index < chain.len() {
                    let removed = chain.remove(index);
                    if !chain.contains(&removed) {
                        effects.remove(&removed);
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
pub enum PresetChange {
    Params(Vec<(usize, EffectEntry)>),
    Structure,
}

impl SignalParameters {
    pub fn updated(&self, edits: Vec<EffectEdit>) -> anyhow::Result<(Self, PresetChange)> {
        let mut edited = self.clone();
        let mut params = Some(Vec::new());
        for (position, edit) in edits.into_iter().enumerate() {
            match (&edit.op, &mut params) {
                (EffectOp::SetParams(effect), Some(params)) => {
                    params.push((edit.index, effect.clone()));
                }
                (EffectOp::SetParams(_), None) => {}
                _ => params = None,
            }
            edit.apply(&mut edited)
                .with_context(|| format!("edit {position}"))?;
        }
        edited.validate()?;
        let change = params
            .map(PresetChange::Params)
            .unwrap_or(PresetChange::Structure);
        Ok((edited, change))
    }
}

impl RegistryEntry for SignalParameters {
    const KIND: &'static str = "signal preset";
    const DEFAULTS: &'static [&'static str] = &[
        include_str!("default_presets/clear_signal.json"),
        include_str!("default_presets/strong_signal.json"),
        include_str!("default_presets/fading_signal.json"),
        include_str!("default_presets/weak_signal.json"),
        include_str!("default_presets/noise_pink.json"),
        include_str!("default_presets/noise_brown.json"),
        include_str!("default_presets/noise_white.json"),
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

impl JsonRegistry<SignalParameters> {
    pub fn default_preset(&self) -> SignalParameters {
        (*self
            .get("clear_signal")
            .expect("clear_signal is a default preset"))
        .clone()
    }
}

#[cfg(test)]
mod tests;
