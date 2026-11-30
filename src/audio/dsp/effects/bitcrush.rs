use crate::audio::dsp::filter::FilterBounds;
use crate::audio::dsp::{Effect, FrameProcessor};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
#[garde(context(FilterBounds))]
pub struct BitcrushParams {
    #[garde(range(min = 1, max = 16))]
    pub bits: u8,
}

#[derive(Clone)]
pub struct Bitcrush {
    params: BitcrushParams,
}

impl Effect for Bitcrush {
    type Params = BitcrushParams;

    fn new(params: &BitcrushParams) -> Self {
        Self { params: *params }
    }

    fn update(&mut self, params: &BitcrushParams) {
        self.params = *params;
    }
}

impl FrameProcessor for Bitcrush {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let step_size = 1.0 / 2.0_f32.powi(self.params.bits as i32 - 1);
        frame.map(|sample| (sample / step_size).round() * step_size)
    }
}
