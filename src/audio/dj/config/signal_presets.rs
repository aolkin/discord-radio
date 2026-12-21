use crate::audio::dj::config::DurationRange;
use crate::audio::dj::duration_from_secs;
use crate::audio::dj::signal_preset::{DEFAULT_PRESET_FADE, SignalPresetPlayback};
use crate::audio::dj::tiered::TimedValue;
use crate::audio::dj::weighted_choice::{Entries, Identity, Weighted, WeightedPool};
use field_trait::field_trait_impl;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[field_trait_impl(WeightedPool<SignalPresetEntry>)]
#[derive(Deserialize, Serialize, Debug, Default, garde::Validate)]
pub struct SignalPresets {
    #[garde(dive)]
    pub entries: Entries<SignalPresetEntry>,
}

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct SignalPresetEntry {
    pub signal_preset: String,
    #[serde(flatten)]
    #[garde(dive)]
    pub duration: DurationRange,
    pub weight: u32,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub fade_duration_seconds: Option<f32>,
}

#[field_trait_impl]
impl Weighted for SignalPresetEntry {
    fn identity(&self) -> Identity {
        Identity::of((
            &self.signal_preset,
            self.duration.min_duration_seconds.to_bits(),
            self.duration.max_duration_seconds.to_bits(),
            self.fade_duration_seconds.map(f32::to_bits),
        ))
    }
}

impl Default for SignalPresetEntry {
    fn default() -> Self {
        Self {
            signal_preset: "clear_signal".to_string(),
            weight: 1,
            fade_duration_seconds: Some(3.0),
            duration: DurationRange::default(),
        }
    }
}

impl TryFrom<&SignalPresetEntry> for TimedValue<SignalPresetPlayback> {
    type Error = anyhow::Error;

    fn try_from(entry: &SignalPresetEntry) -> anyhow::Result<Self> {
        let fade = entry
            .fade_duration_seconds
            .map(duration_from_secs)
            .transpose()?
            .unwrap_or(DEFAULT_PRESET_FADE);
        let preset = SignalPresetPlayback {
            fade_in_duration: Some(fade),
            ..entry.signal_preset.clone().into()
        };
        Ok(TimedValue::temporary(
            preset,
            fade + entry.duration.sample()?,
        ))
    }
}
