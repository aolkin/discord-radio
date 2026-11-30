use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::filter::FilterBounds;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, is_valid_name};
use anyhow::anyhow;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[garde(
        length(max = 16),
        custom(unique_names),
        dive(filter_bounds(&self.effects))
    )]
    pub effects: Vec<EffectEntry>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
#[garde(context(FilterBounds))]
pub struct EffectEntry {
    #[garde(length(min = 1, max = 32), custom(registry_name))]
    pub name: String,
    #[serde(flatten)]
    #[garde(dive)]
    pub effect: EffectParams,
}

fn filter_bounds(effects: &[EffectEntry]) -> FilterBounds {
    let lowest_lowpass = effects
        .iter()
        .filter_map(|entry| match entry.effect {
            EffectParams::Lowpass(lowpass) => Some(lowpass.frequency),
            _ => None,
        })
        .fold(f32::INFINITY, f32::min);
    FilterBounds { lowest_lowpass }
}

fn registry_name(name: &str, _: &FilterBounds) -> garde::Result {
    if !is_valid_name(name) {
        return Err(garde::Error::new(
            "may only contain letters, digits, '-' and '_'",
        ));
    }
    Ok(())
}

fn unique_names(effects: &[EffectEntry], _: &()) -> garde::Result {
    let mut names = HashSet::new();
    match effects.iter().find(|entry| !names.insert(&entry.name)) {
        Some(entry) => Err(garde::Error::new(format!(
            "effect name `{}` is used more than once",
            entry.name
        ))),
        None => Ok(()),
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
        garde::Validate::validate(self)
            .map_err(|report| anyhow!(report.to_string().trim_end().to_owned()))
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
