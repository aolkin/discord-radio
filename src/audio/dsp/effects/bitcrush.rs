use crate::audio::dsp::frame::Frame;
use crate::audio::dsp::{Configurable, FrameProcessor};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct BitcrushParams {
    #[garde(range(min = 1, max = 16))]
    pub bits: u8,
}

#[derive(Clone)]
pub struct Bitcrush {
    params: BitcrushParams,
}

impl Configurable for Bitcrush {
    type Params = BitcrushParams;

    fn new(params: &BitcrushParams) -> Self {
        Self { params: *params }
    }

    fn update(&mut self, params: &BitcrushParams) {
        self.params = *params;
    }
}

impl FrameProcessor for Bitcrush {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let step_size = 1.0 / 2.0_f32.powi(self.params.bits as i32 - 1);
        frame.map_samples(|sample| (sample / step_size).round() * step_size)
    }
}
