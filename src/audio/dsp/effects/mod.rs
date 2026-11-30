pub mod bitcrush;
pub mod clip;
pub mod dropout;
pub mod highpass;
pub mod lowpass;
pub mod noise;
pub mod tremolo;

use crate::audio::dsp::filter::FilterBounds;
use crate::audio::dsp::{Effect, FrameProcessor};
use bitcrush::{Bitcrush, BitcrushParams};
use clip::{Clip, ClipParams};
use dropout::{Dropout, DropoutParams};
use highpass::{Highpass, HighpassParams};
use lowpass::{Lowpass, LowpassParams};
use noise::{Noise, NoiseParams};
use serde::{Deserialize, Serialize};
use tremolo::{Tremolo, TremoloParams};

macro_rules! effect_kinds {
    ($($kind:ident($params:ident)),* $(,)?) => {
        #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
        #[serde(tag = "kind", content = "params", rename_all = "snake_case")]
        #[garde(context(FilterBounds))]
        pub enum EffectParams {
            $($kind(#[garde(dive)] $params),)*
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
                        if processor.accepts(params) => processor.update(params),)*
                    (processor, params) => *processor = Self::new(params),
                }
            }
        }

        impl FrameProcessor for AnyProcessor {
            fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
                match self {
                    $(Self::$kind(processor) => processor.process_frame(frame),)*
                }
            }
        }
    };
}

effect_kinds!(
    Noise(NoiseParams),
    Highpass(HighpassParams),
    Lowpass(LowpassParams),
    Tremolo(TremoloParams),
    Clip(ClipParams),
    Bitcrush(BitcrushParams),
    Dropout(DropoutParams),
);
