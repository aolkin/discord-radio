use crate::audio::SAMPLE_RATE;
use crate::audio::dsp::effects::{EffectKind, EffectParams};
use crate::audio::dsp::filter::FilterBounds;
use crate::audio::dsp::{Effect, FrameProcessor};
use crate::audio::lerp::lerp_struct;
use rand::{RngExt, rngs::StdRng};
use serde::{Deserialize, Serialize};

lerp_struct! {
    #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
    #[garde(context(FilterBounds))]
    pub struct DropoutParams {
        #[garde(range(min = 0.0, max = 1.0))]
        pub probability: f32,
        #[garde(range(min = 0.0, max = 2000.0))]
        pub min_ms: f32,
        #[garde(range(min = self.min_ms, max = 2000.0))]
        pub max_ms: f32,
    }
}

pub struct Dropout {
    params: DropoutParams,
    frames_until_next_check: u32,
    dropout_frames_remaining: u32,
    rng: StdRng,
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

impl Effect for Dropout {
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
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        if self.should_dropout() {
            [0.0, 0.0]
        } else {
            frame
        }
    }
}

#[typetag::serde(name = "dropout")]
impl EffectParams for DropoutParams {}

impl EffectKind for DropoutParams {
    type Processor = Dropout;

    fn neutral(&self) -> Self {
        Self {
            probability: 0.0,
            ..*self
        }
    }
}
