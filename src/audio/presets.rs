use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_EFFECTS: usize = 16;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(dive)]
    pub sources: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[garde(length(max = MAX_EFFECTS), dive)]
    pub effects: BTreeMap<String, EffectEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(custom(chain_of(&self.effects)))]
    pub chain: Vec<String>,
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
    pub fn chained(&self) -> impl Iterator<Item = (&String, &EffectEntry)> {
        self.chain.iter().map(|name| (name, &self.effects[name]))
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
