use crate::audio::dj::tiered::ConfigurableTier;
use crate::audio::secs_to_frames;
use serde::{Deserialize, Serialize};

pub const DEFAULT_PRESET_FADE_SECS: f64 = 2.0;

pub fn default_preset_fade(tier: ConfigurableTier) -> Option<u64> {
    match tier {
        ConfigurableTier::Manual => None,
        ConfigurableTier::Override => Some(secs_to_frames(DEFAULT_PRESET_FADE_SECS)),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalPresetPlayback {
    pub name: String,
    pub fade_in_frames: Option<u64>,
    pub fade_out_frames: Option<u64>,
}

impl SignalPresetPlayback {
    pub fn fade_in(&self) -> u64 {
        self.fade_in_frames.unwrap_or_else(|| secs_to_frames(1.0))
    }

    pub fn fade_out(&self) -> u64 {
        self.fade_out_frames.unwrap_or_else(|| secs_to_frames(1.5))
    }
}

impl From<String> for SignalPresetPlayback {
    fn from(name: String) -> Self {
        Self {
            name,
            fade_in_frames: None,
            fade_out_frames: None,
        }
    }
}

impl<T> From<&T> for SignalPresetPlayback
where
    T: Clone + Into<String>,
{
    fn from(value: &T) -> Self {
        let name: String = value.clone().into();
        name.into()
    }
}
