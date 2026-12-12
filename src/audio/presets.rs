use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(dive)]
    pub sources: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[garde(length(max = 16), dive)]
    pub effects: BTreeMap<String, EffectEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(custom(validate_chain_of(&self.effects)))]
    pub chain: Vec<String>,
}

fn validate_chain_of(
    effects: &BTreeMap<String, EffectEntry>,
) -> impl FnOnce(&Vec<String>, &()) -> garde::Result + '_ {
    move |chain, _| {
        let mut seen = HashSet::new();
        for name in chain {
            if !effects.contains_key(name) {
                return Err(garde::Error::new(format!("no effect named {name:?}")));
            }
            if !seen.insert(name) {
                return Err(garde::Error::new(format!("effect {name:?} appears twice")));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ChainEdit {
    SetEffect {
        name: String,
        #[serde(flatten)]
        entry: EffectEntry,
    },
    DeleteEffect {
        name: String,
    },
    SetChain {
        chain: Vec<String>,
    },
}

impl ChainEdit {
    fn apply(self, preset: &mut SignalParameters) -> anyhow::Result<()> {
        match self {
            Self::SetEffect { name, entry } => {
                preset.effects.insert(name, entry);
            }
            Self::DeleteEffect { name } => {
                if preset.chain.contains(&name) {
                    bail!("effect {name:?} is still in the chain");
                }
                if preset.effects.remove(&name).is_none() {
                    bail!("no effect named {name:?}");
                }
            }
            Self::SetChain { chain } => preset.chain = chain,
        }
        Ok(())
    }
}

impl SignalParameters {
    pub fn updated(&self, edits: Vec<ChainEdit>) -> anyhow::Result<Self> {
        let mut edited = self.clone();
        for (position, edit) in edits.into_iter().enumerate() {
            edit.apply(&mut edited)
                .with_context(|| format!("edit {position}"))?;
        }
        edited.validate()?;
        Ok(edited)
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
