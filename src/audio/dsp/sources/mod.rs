pub mod noise;

use crate::audio::dsp::{Configurable, EmptyParams, FrameProcessor};
use crate::audio::helpers::perceptual_level_to_amplitude;
use crate::audio::presets::SignalParameters;
use noise::{
    BrownNoiseState as BrownNoise, PinkNoiseState as PinkNoise, WhiteNoiseState as WhiteNoise,
};
use serde::{Deserialize, Serialize};
use std::iter::Sum;
use std::ops::{Deref, DerefMut};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SourceEntry {
    #[serde(flatten)]
    #[garde(dive)]
    pub params: SourceParams,
    #[garde(range(min = 0.0, max = 2.0))]
    pub level: f32,
}

pub trait SampleGenerator {
    fn next(&mut self) -> f32;
}

pub trait FrameGenerator {
    fn next(&mut self) -> [f32; 2];
}

impl<T: SampleGenerator> FrameGenerator for T {
    fn next(&mut self) -> [f32; 2] {
        [SampleGenerator::next(self); 2]
    }
}

impl<T: FrameGenerator> FrameProcessor<()> for T {
    fn process_frame(&mut self, _: ()) -> [f32; 2] {
        FrameGenerator::next(self)
    }
}

kinds!(
    SourceParams,
    AnySource,
    (),
    WhiteNoise(EmptyParams),
    PinkNoise(EmptyParams),
    BrownNoise(EmptyParams),
);

#[derive(Clone)]
pub struct SignalSource {
    source: AnySource,
    amplitude: f32,
}

impl Configurable for SignalSource {
    type Params = SourceEntry;

    fn new(entry: &SourceEntry) -> Self {
        Self {
            source: AnySource::new(&entry.params),
            amplitude: perceptual_level_to_amplitude(entry.level),
        }
    }

    fn update(&mut self, entry: &SourceEntry) {
        self.source.update(&entry.params);
        self.amplitude = perceptual_level_to_amplitude(entry.level);
    }
}

impl FrameGenerator for SignalSource {
    fn next(&mut self) -> [f32; 2] {
        let [left, right] = self.source.process_frame(());
        [left * self.amplitude, right * self.amplitude]
    }
}

impl From<&SignalParameters> for Vec<SignalSource> {
    fn from(value: &SignalParameters) -> Self {
        value.sources.iter().map(SignalSource::new).collect()
    }
}

pub trait FrameSource {
    fn next_frame(&mut self) -> Frame;
}

impl<T: FrameGenerator, C: DerefMut<Target = [T]>> FrameSource for C {
    fn next_frame(&mut self) -> Frame {
        self.iter_mut().render()
    }
}

#[derive(Copy, Clone)]
pub struct Frame([f32; 2]);

impl Default for Frame {
    fn default() -> Self {
        Self([0.0, 0.0])
    }
}

impl std::ops::Add for Frame {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Frame([self[0] + rhs[0], self[1] + rhs[1]])
    }
}

impl std::ops::Add<[f32; 2]> for Frame {
    type Output = Self;

    fn add(self, rhs: [f32; 2]) -> Self::Output {
        Frame([self[0] + rhs[0], self[1] + rhs[1]])
    }
}

impl std::ops::Mul<f32> for Frame {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self::Output {
        Frame([self[0] * rhs, self[1] * rhs])
    }
}

impl Deref for Frame {
    type Target = [f32; 2];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<[f32; 2]> for Frame {
    fn from(value: [f32; 2]) -> Self {
        Frame(value)
    }
}

impl FrameGenerator for Frame {
    fn next(&mut self) -> [f32; 2] {
        self.0
    }
}

impl FrameSource for Frame {
    fn next_frame(&mut self) -> Self {
        *self
    }
}

trait FrameRenderer {
    fn render(self) -> Frame;
}

impl<'a, T: FrameGenerator + 'a, I: Iterator<Item = &'a mut T>> FrameRenderer for I {
    fn render(self) -> Frame {
        self.fold(Frame::default(), |sum, source| sum + source.next())
    }
}

impl<T: FrameSource> Sum<T> for Frame {
    fn sum<I: Iterator<Item = T>>(iter: I) -> Frame {
        iter.fold(Frame::default(), |sum, mut source| {
            sum + source.next_frame()
        })
    }
}
