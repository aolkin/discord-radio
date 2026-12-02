use crate::audio::dsp::effects::{EffectEntry, EffectParams};
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::mem::discriminant;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[garde(length(max = 16), dive)]
    pub effects: Vec<EffectEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EffectEdit {
    Add {
        index: usize,
        #[serde(flatten)]
        effect: EffectEntry,
    },
    SetParams {
        index: usize,
        #[serde(flatten)]
        effect: EffectEntry,
    },
    Replace {
        index: usize,
        #[serde(flatten)]
        effect: EffectEntry,
    },
    Remove {
        index: usize,
    },
}

impl EffectEdit {
    fn apply(self, effects: &mut Vec<EffectEntry>) -> anyhow::Result<()> {
        match self {
            EffectEdit::Add { index, effect } => {
                if index > effects.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                effects.insert(index, effect);
            }
            EffectEdit::SetParams { index, effect } => {
                let Some(current) = effects.get_mut(index) else {
                    bail!("no effect at index {index}");
                };
                if discriminant(&current.params) != discriminant(&effect.params) {
                    bail!("effect {index} is a different kind");
                }
                *current = effect;
            }
            EffectEdit::Replace { index, effect } => {
                if index > effects.len() {
                    bail!("index {index} is past the end of the effects list");
                }
                if index == effects.len() {
                    effects.push(effect);
                } else {
                    effects[index] = effect;
                }
            }
            EffectEdit::Remove { index } => {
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
    Params(Vec<(usize, EffectParams)>),
    Structure,
}

impl SignalParameters {
    pub fn updated(&self, edits: Vec<EffectEdit>) -> anyhow::Result<(Self, PresetChange)> {
        let mut effects = self.effects.clone();
        let mut params = Some(Vec::new());
        for (position, edit) in edits.into_iter().enumerate() {
            match (&edit, &mut params) {
                (EffectEdit::SetParams { index, effect }, Some(params)) => {
                    params.push((*index, effect.params));
                }
                (EffectEdit::SetParams { .. }, None) => {}
                _ => params = None,
            }
            edit.apply(&mut effects)
                .with_context(|| format!("edit {position}"))?;
        }
        let edited = Self {
            name: self.name.clone(),
            effects,
        };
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
