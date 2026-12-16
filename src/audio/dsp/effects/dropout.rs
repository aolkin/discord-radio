use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::duration_to_frames;
use crate::audio::frame::Frame;
use rand::{RngExt, rngs::SmallRng};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const CHECK_INTERVAL: Duration = Duration::from_millis(100);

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
    frames_until_next_check: u64,
    dropout_frames_remaining: u64,
    rng: SmallRng,
}

impl DropoutParams {
    fn min(&self) -> Duration {
        Duration::from_secs_f32(self.min_ms / 1000.0)
    }

    fn max(&self) -> Duration {
        Duration::from_secs_f32(self.max_ms / 1000.0)
    }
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

        self.frames_until_next_check = duration_to_frames(CHECK_INTERVAL);

        let probability = self.params.probability / 10.0;

        if self.rng.random::<f32>() < probability {
            let duration = self.rng.random_range(self.params.min()..=self.params.max());
            self.dropout_frames_remaining = duration_to_frames(duration);
            return true;
        }

        false
    }
}

impl Configurable for Dropout {
    type Params = DropoutParams;

    fn new(params: &DropoutParams) -> Self {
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
