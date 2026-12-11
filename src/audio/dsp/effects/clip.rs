use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::ramp::{EDIT_RAMP_FRAMES, Ramp};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct ClipParams {
    #[garde(range(min = 0.0, max = 100.0))]
    pub pregain: f32,
    #[garde(range(min = 0.0, max = 2.0))]
    pub threshold: f32,
}

#[derive(Clone)]
pub struct Clip {
    pregain: Ramp,
    threshold: Ramp,
}

impl Configurable for Clip {
    type Params = ClipParams;

    fn new(params: &ClipParams, clock: &FrameCounter) -> Self {
        Self {
            pregain: Ramp::steady(params.pregain, clock),
            threshold: Ramp::steady(params.threshold, clock),
        }
    }

    fn update(&mut self, params: &ClipParams) {
        self.pregain.retarget(params.pregain, EDIT_RAMP_FRAMES);
        self.threshold.retarget(params.threshold, EDIT_RAMP_FRAMES);
    }
}

impl FrameProcessor for Clip {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let pregain = self.pregain.current_value();
        let threshold = self.threshold.current_value();
        frame.map_samples(|sample| soft_clip(sample * pregain, threshold))
    }
}

fn soft_clip(sample: f32, threshold: f32) -> f32 {
    if sample.abs() < threshold {
        sample
    } else {
        threshold * sample.signum() * (1.0 - (-sample.abs() / threshold).exp())
    }
}
