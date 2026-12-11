use crate::audio::dsp::lfo::LFO;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::ramp::{EDIT_RAMP_FRAMES, Ramp};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct TremoloParams {
    #[garde(range(min = 0.0, max = 1.0))]
    pub depth: f32,
    #[garde(range(min = 0.0, max = 20.0))]
    pub rate: f32,
    #[garde(range(min = 0.0, max = 1.0))]
    pub jitter: f32,
}

#[derive(Clone)]
pub struct Tremolo {
    lfo: LFO,
    depth: Ramp,
}

impl Configurable for Tremolo {
    type Params = TremoloParams;

    fn new(params: &TremoloParams, clock: &FrameCounter) -> Self {
        Self {
            lfo: LFO::new(params.rate, params.jitter),
            depth: Ramp::steady(params.depth, clock),
        }
    }

    fn update(&mut self, params: &TremoloParams) {
        self.depth.retarget(params.depth, EDIT_RAMP_FRAMES);
        self.lfo.set_frequency(params.rate);
        self.lfo.set_amplitude_jitter(params.jitter);
    }
}

impl FrameProcessor for Tremolo {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let lfo = self.lfo.next();
        let depth = self.depth.current_value();
        let gain = 1.0 - depth + (lfo * 0.5 + 0.5) * depth;
        frame * gain
    }
}
