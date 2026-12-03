pub mod bitcrush;
pub mod clip;
pub mod dropout;
pub mod highpass;
pub mod lowpass;
pub mod noise;
pub mod tremolo;

use crate::audio::dsp::frame::Frame;
use crate::audio::dsp::{Configurable, FrameProcessor};
use bitcrush::{Bitcrush, BitcrushParams};
use clip::{Clip, ClipParams};
use dropout::{Dropout, DropoutParams};
use garde::Validate;
use highpass::{Highpass, HighpassParams};
use lowpass::{Lowpass, LowpassParams};
use noise::{BrownNoise, NoiseParams, PinkNoise, WhiteNoise};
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

macro_rules! effect_kinds {
    ($($kind:ident($params:ident)),* $(,)?) => {
        #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
        #[serde(tag = "kind", content = "params", rename_all = "snake_case")]
        pub enum EffectParams {
            $($kind($params),)*
        }

        impl Validate for EffectParams {
            type Context = ();

            fn validate_into(
                &self,
                context: &(),
                parent: &mut dyn FnMut() -> garde::Path,
                report: &mut garde::Report,
            ) {
                match self {
                    $(Self::$kind(params) => params.validate_into(context, parent, report),)*
                }
            }
        }

        #[derive(Clone)]
        pub enum AnyProcessor {
            $($kind($kind),)*
        }

        impl AnyProcessor {
            pub fn new(params: &EffectParams) -> Self {
                match params {
                    $(EffectParams::$kind(params) => Self::$kind($kind::new(params)),)*
                }
            }

            pub fn update(&mut self, params: &EffectParams) {
                match (self, params) {
                    $((Self::$kind(processor), EffectParams::$kind(params))
                        => processor.update(params),)*
                    (processor, params) => *processor = Self::new(params),
                }
            }
        }

        impl FrameProcessor for AnyProcessor {
            fn process_frame(&mut self, frame: Frame) -> Frame {
                match self {
                    $(Self::$kind(processor) => processor.process_frame(frame),)*
                }
            }
        }
    };
}

effect_kinds!(
    WhiteNoise(NoiseParams),
    PinkNoise(NoiseParams),
    BrownNoise(NoiseParams),
    Highpass(HighpassParams),
    Lowpass(LowpassParams),
    Tremolo(TremoloParams),
    Clip(ClipParams),
    Bitcrush(BitcrushParams),
    Dropout(DropoutParams),
);
