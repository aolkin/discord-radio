pub mod bitcrush;
pub mod clip;
pub mod dropout;
pub mod highpass;
pub mod lowpass;
pub mod noise;
pub mod tremolo;

use crate::audio::dsp::filter::FilterBounds;
use crate::audio::dsp::{Effect, FrameProcessor};
use crate::bucket::registry::is_valid_name;
use bitcrush::{Bitcrush, BitcrushParams};
use clip::{Clip, ClipParams};
use dropout::{Dropout, DropoutParams};
use garde::Validate;
use highpass::{Highpass, HighpassParams};
use lowpass::{Lowpass, LowpassParams};
use noise::{Noise, NoiseParams};
use serde::{Deserialize, Serialize};
use tremolo::{Tremolo, TremoloParams};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
#[garde(context(FilterBounds))]
pub struct EffectEntry {
    #[garde(length(min = 1, max = 32), custom(registry_name))]
    pub name: String,
    #[serde(flatten)]
    #[garde(dive)]
    pub params: EffectParams,
}

fn registry_name(name: &str, _: &FilterBounds) -> garde::Result {
    if !is_valid_name(name) {
        return Err(garde::Error::new(
            "may only contain letters, digits, '-' and '_'",
        ));
    }
    Ok(())
}

macro_rules! effect_kinds {
    ($($kind:ident($params:ident)),* $(,)?) => {
        #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
        #[serde(tag = "kind", content = "params", rename_all = "snake_case")]
        pub enum EffectParams {
            $($kind($params),)*
        }

        impl Validate for EffectParams {
            type Context = FilterBounds;

            fn validate_into(
                &self,
                bounds: &FilterBounds,
                parent: &mut dyn FnMut() -> garde::Path,
                report: &mut garde::Report,
            ) {
                match self {
                    $(Self::$kind(params) => params.validate_into(bounds, parent, report),)*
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
