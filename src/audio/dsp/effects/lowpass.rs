use crate::audio::dsp::filter::{FILTER_HZ, StereoFilter};
use crate::audio::dsp::frame::Frame;
use crate::audio::dsp::{Configurable, FrameProcessor};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct LowpassParams {
    #[garde(range(min = FILTER_HZ.0, max = FILTER_HZ.1))]
    pub frequency: f32,
}

#[derive(Clone)]
pub struct Lowpass {
    filter: StereoFilter,
}

impl Configurable for Lowpass {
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
    fn process_frame(&mut self, frame: Frame) -> Frame {
        self.filter.process_frame(frame)
    }
}
