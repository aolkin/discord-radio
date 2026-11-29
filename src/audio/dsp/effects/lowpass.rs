use crate::audio::dsp::effects::{EffectKind, EffectParams};
use crate::audio::dsp::filter::{FILTER_HZ, FilterBounds, StereoFilter};
use crate::audio::dsp::{Effect, FrameProcessor};
use crate::audio::lerp::lerp_struct;
use serde::{Deserialize, Serialize};

lerp_struct! {
    #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
    #[garde(context(FilterBounds))]
    pub struct LowpassParams {
        #[garde(range(min = FILTER_HZ.0, max = FILTER_HZ.1))]
        pub frequency: f32,
    }
}

#[typetag::serde(name = "lowpass")]
impl EffectParams for LowpassParams {}

impl EffectKind for LowpassParams {
    type Processor = Lowpass;

    fn neutral(&self) -> Self {
        Self {
            frequency: FILTER_HZ.1,
        }
    }
}

#[derive(Clone)]
pub struct Lowpass {
    filter: StereoFilter,
}

impl Effect for Lowpass {
    type Params = LowpassParams;

    fn new(params: &LowpassParams) -> Self {
        Self {
            filter: StereoFilter::new(biquad::Type::LowPass, params.frequency),
        }
    }

    fn update(&mut self, params: &LowpassParams) {
        self.filter.set_frequency(params.frequency);
    }
}

impl FrameProcessor for Lowpass {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.filter.process_frame(frame)
    }
}
