use crate::audio::SAMPLE_RATE;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use rand::{RngExt, rngs::SmallRng};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct DropoutParams {
    #[garde(range(min = 0.0, max = 1.0))]
    pub probability: f32,
    #[garde(range(min = 0.0, max = 2000.0))]
    pub min_ms: f32,
    #[garde(range(min = self.min_ms, max = 2000.0))]
    pub max_ms: f32,
}

#[derive(Clone)]
pub struct Dropout {
    params: DropoutParams,
    frames_until_next_check: u32,
    dropout_frames_remaining: u32,
    rng: SmallRng,
}

impl Dropout {
    fn should_dropout(&mut self) -> bool {
        if self.dropout_frames_remaining > 0 {
            self.dropout_frames_remaining -= 1;
            return true;
        }

        if self.frames_until_next_check > 0 {
            self.frames_until_next_check -= 1;
            return false;
        }

        let check_interval_frames = SAMPLE_RATE as f32 / 10.0;
        self.frames_until_next_check = check_interval_frames as u32;

        let probability = self.params.probability / 10.0;

        if self.rng.random::<f32>() < probability {
            let duration_ms = self
                .rng
                .random_range(self.params.min_ms..=self.params.max_ms);
            let duration_frames = (duration_ms / 1000.0 * SAMPLE_RATE as f32) as u32;
            self.dropout_frames_remaining = duration_frames;
            return true;
        }

        false
    }
}

impl Configurable for Dropout {
    type Params = DropoutParams;

    fn new(params: &DropoutParams, _: &FrameCounter) -> Self {
        Self {
            params: *params,
            frames_until_next_check: 0,
            dropout_frames_remaining: 0,
            rng: rand::make_rng(),
        }
    }

    fn update(&mut self, params: &DropoutParams) {
        self.params = *params;
    }
}

impl FrameProcessor for Dropout {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        if self.should_dropout() {
            Frame::default()
        } else {
            frame
        }
    }
}
