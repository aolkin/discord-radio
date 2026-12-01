use crate::audio::dsp::effects::EffectEntry;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::mem::discriminant;

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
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
    Remove {
        index: usize,
    },
    Move {
        from: usize,
        to: usize,
    },
}

impl SignalParameters {
    pub fn apply(&mut self, edit: EffectEdit) -> anyhow::Result<()> {
        let mut effects = self.effects.clone();
        match edit {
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
                    bail!(
                        "effect {index} is a different kind; change an effect's kind with add and remove"
                    );
                }
                *current = effect;
            }
            EffectEdit::Remove { index } => {
                if index >= effects.len() {
                    bail!("no effect at index {index}");
                }
                effects.remove(index);
            }
            EffectEdit::Move { from, to } => {
                if from >= effects.len() || to >= effects.len() {
                    bail!(
                        "cannot move effect {from} to {to} in a list of {}",
                        effects.len()
                    );
                }
                let entry = effects.remove(from);
                effects.insert(to, entry);
            }
        }
        let edited = Self {
            name: self.name.clone(),
            effects,
        };
        edited.validate()?;
        *self = edited;
        Ok(())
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
