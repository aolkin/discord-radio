pub mod bitcrush;
pub mod clip;
pub mod dropout;
pub mod highpass;
pub mod lowpass;
pub mod tremolo;

use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use bitcrush::{Bitcrush, BitcrushParams};
use clip::{Clip, ClipParams};
use dropout::{Dropout, DropoutParams};
use highpass::{Highpass, HighpassParams};
use lowpass::{Lowpass, LowpassParams};
use serde::{Deserialize, Serialize};
use tremolo::{Tremolo, TremoloParams};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct EffectEntry {
    #[serde(default = "full_mix", skip_serializing_if = "is_full_mix")]
    #[garde(range(min = 0.0, max = 1.0))]
    pub mix: f32,
    #[serde(flatten)]
    #[garde(dive)]
    pub params: EffectParams,
}

fn is_full_mix(mix: &f32) -> bool {
    *mix == 1.0
}

fn full_mix() -> f32 {
    1.0
}

impl EffectParams {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Highpass(_) => "highpass",
            Self::Lowpass(_) => "lowpass",
            Self::Tremolo(_) => "tremolo",
            Self::Clip(_) => "clip",
            Self::Bitcrush(_) => "bitcrush",
            Self::Dropout(_) => "dropout",
        }
    }
}

kinds!(
    EffectParams,
    AnyProcessor,
    Frame,
    Highpass(HighpassParams),
    Lowpass(LowpassParams),
    Tremolo(TremoloParams),
    Clip(ClipParams),
    Bitcrush(BitcrushParams),
    Dropout(DropoutParams),
);
