use crate::audio::dj::config::DurationRange;
use crate::audio::dj::signal_preset::{DEFAULT_PRESET_FADE_SECS, SignalPresetPlayback};
use crate::audio::dj::tiered::TimedValue;
use crate::audio::dj::weighted_choice::{Entries, Identity, Weighted, WeightedPool};
use crate::audio::secs_to_frames;
use field_trait::field_trait_impl;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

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

impl From<&SignalPresetEntry> for TimedValue<SignalPresetPlayback> {
    fn from(entry: &SignalPresetEntry) -> Self {
        let fade_secs = entry
            .fade_duration_seconds
            .map_or(DEFAULT_PRESET_FADE_SECS, f64::from);
        let fade = Duration::from_secs_f64(fade_secs);
        let preset = SignalPresetPlayback {
            fade_in_frames: Some(secs_to_frames(fade_secs)),
            ..entry.signal_preset.clone().into()
        };
        TimedValue::temporary(preset, fade + entry.duration.sample())
    }
}
