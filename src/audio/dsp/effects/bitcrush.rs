use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::ramp::{EDIT_RAMP_FRAMES, Ramp};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct BitcrushParams {
    #[garde(range(min = 1, max = 16))]
    pub bits: u8,
}

#[derive(Clone)]
pub struct Bitcrush {
    bits: Ramp,
}

impl Configurable for Bitcrush {
    type Params = BitcrushParams;

    fn new(params: &BitcrushParams, clock: &FrameCounter) -> Self {
        Self {
            bits: Ramp::steady(params.bits.into(), clock),
        }
    }

    fn update(&mut self, params: &BitcrushParams) {
        self.bits.retarget(params.bits.into(), EDIT_RAMP_FRAMES);
    }
}

impl FrameProcessor for Bitcrush {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let step_size = 1.0 / 2.0_f32.powf(self.bits.current_value() - 1.0);
        frame.map_samples(|sample| (sample / step_size).round() * step_size)
    }
}
