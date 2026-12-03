use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::mem::discriminant;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(dive)]
    pub sources: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(length(max = 16), dive)]
    pub effects: Vec<EffectEntry>,
}

#[derive(Debug, Deserialize)]
pub struct EffectEdit {
    index: usize,
    #[serde(flatten)]
    op: EffectOp,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum EffectOp {
    Add(EffectEntry),
    SetParams(EffectEntry),
    Replace(EffectEntry),
    Remove,
}

impl EffectEdit {
    fn apply(self, effects: &mut Vec<EffectEntry>) -> anyhow::Result<()> {
        let index = self.index;
        match self.op {
            EffectOp::Add(effect) => {
                if index > effects.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                effects.insert(index, effect);
            }
            EffectOp::SetParams(effect) => {
                let Some(current) = effects.get_mut(index) else {
                    bail!("no effect at index {index}");
                };
                if discriminant(&current.params) != discriminant(&effect.params) {
                    bail!("effect {index} is a different kind");
                }
                *current = effect;
            }
            EffectOp::Replace(effect) => {
                if index > effects.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                if index == effects.len() {
                    effects.push(effect);
                } else {
                    effects[index] = effect;
                }
            }
            EffectOp::Remove => {
                if index < effects.len() {
                    effects.remove(index);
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
            edit.apply(&mut edited.effects)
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
