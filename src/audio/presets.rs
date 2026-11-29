use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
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

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
#[garde(context(FilterBounds))]
pub struct EffectEntry {
    #[garde(length(min = 1, max = 32), custom(registry_name))]
    pub name: String,
    #[serde(flatten)]
    #[garde(dive)]
    pub effect: Box<dyn EffectParams>,
}

fn filter_bounds(effects: &[EffectEntry]) -> FilterBounds {
    let lowest_lowpass = effects
        .iter()
        .filter_map(|entry| entry.effect.as_any().downcast_ref::<LowpassParams>())
        .map(|lowpass| lowpass.frequency)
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

impl PartialEq for EffectEntry {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.effect.eq_dyn(&*other.effect)
    }
}

impl EffectEntry {
    fn with_effect(&self, effect: Box<dyn EffectParams>) -> Self {
        Self {
            name: self.name.clone(),
            effect,
        }
    }
}

impl SignalParameters {
    pub fn interpolate(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mut unmatched: Vec<Option<&EffectEntry>> = self.effects.iter().map(Some).collect();
        let mut effects: Vec<(Option<usize>, EffectEntry)> = other
            .effects
            .iter()
            .map(|to| {
                // `self` may itself be mid-fade and hold one name twice (a kind change), so each
                // `to` effect claims the first unclaimed `from` effect with its name and kind.
                let matched = unmatched.iter_mut().enumerate().find_map(|(index, from)| {
                    let effect = from
                        .filter(|from| from.name == to.name)?
                        .effect
                        .lerp_dyn(&*to.effect, t)?;
                    *from = None;
                    Some((index, effect))
                });
                match matched {
                    Some((index, effect)) => (Some(index), to.with_effect(effect)),
                    None => (None, to.with_effect(to.effect.fade_in(t))),
                }
            })
            .collect();
        // A `from` effect with no match fades out right after the effect that preceded it in
        // `from`, so an effect whose kind changes fades out next to its replacement.
        for (index, from) in unmatched.into_iter().enumerate() {
            let Some(from) = from else { continue };
            let position = match index.checked_sub(1) {
                Some(previous) => effects
                    .iter()
                    .position(|(source, _)| *source == Some(previous))
                    .map_or(0, |position| position + 1),
                None => 0,
            };
            effects.insert(
                position,
                (Some(index), from.with_effect(from.effect.fade_in(1.0 - t))),
            );
        }
        Self {
            name: format!("{}→{}", self.name, other.name),
            effects: effects.into_iter().map(|(_, entry)| entry).collect(),
        }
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
