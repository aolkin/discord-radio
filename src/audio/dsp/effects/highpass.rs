use crate::audio::dsp::filter::{FILTER_HZ, StereoFilter};
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct HighpassParams {
    #[garde(range(min = FILTER_HZ.0, max = FILTER_HZ.1))]
    pub frequency: f32,
}

#[derive(Clone)]
pub struct Highpass {
    filter: StereoFilter,
}

impl Configurable for Highpass {
    type Params = HighpassParams;

    fn new(params: &HighpassParams, clock: &FrameCounter) -> Self {
        Self {
            filter: StereoFilter::new(biquad::Type::HighPass, params.frequency, clock),
        }
    }

    fn update(&mut self, params: &HighpassParams) {
        self.filter.set_frequency(params.frequency);
    }
}

impl FrameProcessor for Highpass {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        self.filter.process_frame(frame)
    }
}
