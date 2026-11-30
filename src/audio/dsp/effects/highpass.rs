use crate::audio::dsp::filter::{FILTER_HZ, FilterBounds, StereoFilter, below_lowest_lowpass};
use crate::audio::dsp::{Effect, FrameProcessor};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
#[garde(context(FilterBounds))]
pub struct HighpassParams {
    #[garde(range(min = FILTER_HZ.0, max = FILTER_HZ.1), custom(below_lowest_lowpass))]
    pub frequency: f32,
}

#[derive(Clone)]
pub struct Highpass {
    filter: StereoFilter,
}

impl Effect for Highpass {
    type Params = HighpassParams;

    fn new(params: &HighpassParams) -> Self {
        Self {
            filter: StereoFilter::new(biquad::Type::HighPass, params.frequency),
        }
    }

    fn update(&mut self, params: &HighpassParams) {
        self.filter.set_frequency(params.frequency);
    }
}

impl FrameProcessor for Highpass {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.filter.process_frame(frame)
    }
}
