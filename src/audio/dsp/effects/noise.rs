use crate::audio::dsp::frame::Frame;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::helpers::perceptual_level_to_amplitude;
use rand::{RngExt, rngs::SmallRng};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct NoiseParams {
    #[garde(range(min = 0.0, max = 2.0))]
    pub level: f32,
}

pub trait NoiseSource: Clone + Default {
    fn next(&mut self) -> f32;
}

#[derive(Clone)]
pub struct Noise<Source> {
    source: Source,
    amplitude: f32,
}

pub type WhiteNoise = Noise<WhiteNoiseState>;
pub type PinkNoise = Noise<PinkNoiseState>;
pub type BrownNoise = Noise<BrownNoiseState>;

impl<Source: NoiseSource> Configurable for Noise<Source> {
    type Params = NoiseParams;

    fn new(params: &NoiseParams) -> Self {
        Self {
            source: Source::default(),
            amplitude: perceptual_level_to_amplitude(params.level),
        }
    }

    fn update(&mut self, params: &NoiseParams) {
        self.amplitude = perceptual_level_to_amplitude(params.level);
    }
}

impl<Source: NoiseSource> FrameProcessor for Noise<Source> {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let sample = self.source.next() * self.amplitude;
        frame + Frame::new(sample, sample)
    }
}

#[derive(Clone)]
pub struct WhiteNoiseState {
    rng: SmallRng,
}

impl Default for WhiteNoiseState {
    fn default() -> Self {
        Self {
            rng: rand::make_rng(),
        }
    }
}

impl NoiseSource for WhiteNoiseState {
    fn next(&mut self) -> f32 {
        self.rng.random::<f32>() * 2.0 - 1.0
    }
}

#[derive(Clone)]
pub struct PinkNoiseState {
    state: [f32; 7],
    counter: u32,
    rng: SmallRng,
}

impl Default for PinkNoiseState {
    fn default() -> Self {
        Self {
            state: [0.0; 7],
            counter: 0,
            rng: rand::make_rng(),
        }
    }
}

impl NoiseSource for PinkNoiseState {
    fn next(&mut self) -> f32 {
        let mut pink = 0.0;

        for i in 0..7 {
            if self.counter.is_multiple_of(1 << i) {
                self.state[i] = self.rng.random::<f32>() * 2.0 - 1.0;
            }
            pink += self.state[i];
        }

        self.counter = self.counter.wrapping_add(1);

        pink / 7.0
    }
}

#[derive(Clone)]
pub struct BrownNoiseState {
    last_value: f32,
    rng: SmallRng,
}

impl Default for BrownNoiseState {
    fn default() -> Self {
        Self {
            last_value: 0.0,
            rng: rand::make_rng(),
        }
    }
}

impl NoiseSource for BrownNoiseState {
    fn next(&mut self) -> f32 {
        let white = self.rng.random::<f32>() * 2.0 - 1.0;
        self.last_value = (self.last_value + white * 0.02).clamp(-1.0, 1.0);
        self.last_value
    }
}
