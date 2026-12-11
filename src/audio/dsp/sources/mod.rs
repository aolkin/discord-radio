pub mod noise;

use crate::audio::dsp::{Configurable, EmptyParams, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::helpers::perceptual_level_to_amplitude;
use noise::{
    BrownNoiseState as BrownNoise, PinkNoiseState as PinkNoise, WhiteNoiseState as WhiteNoise,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SourceEntry {
    #[serde(flatten)]
    #[garde(dive)]
    pub params: SourceParams,
    #[garde(range(min = 0.0, max = 2.0))]
    pub level: f32,
}

trait SampleGenerator {
    fn next(&mut self) -> f32;
}

trait FrameGenerator {
    fn next(&mut self) -> Frame;
}

impl<T: SampleGenerator> FrameGenerator for T {
    fn next(&mut self) -> Frame {
        Frame::mono(SampleGenerator::next(self))
    }
}

impl<T: FrameGenerator> FrameProcessor<()> for T {
    fn process_frame(&mut self, _: ()) -> Frame {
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
pub struct SignalSourceStage {
    source: AnySource,
    amplitude: f32,
}

impl Configurable for SignalSourceStage {
    type Params = SourceEntry;

    fn new(entry: &SourceEntry, clock: &FrameCounter) -> Self {
        Self {
            source: AnySource::new(&entry.params, clock),
            amplitude: perceptual_level_to_amplitude(entry.level),
        }
    }

    fn update(&mut self, entry: &SourceEntry) {
        self.source.update(&entry.params);
        self.amplitude = perceptual_level_to_amplitude(entry.level);
    }
}

impl FrameProcessor<()> for SignalSourceStage {
    fn process_frame(&mut self, _: ()) -> Frame {
        if self.amplitude == 0.0 {
            return Frame::default();
        }
        self.source.process_frame(()) * self.amplitude
    }
}

impl FrameProcessor<()> for Vec<SignalSourceStage> {
    fn process_frame(&mut self, _: ()) -> Frame {
        self.iter_mut()
            .fold(Frame::default(), |sum, stage| sum + stage.process_frame(()))
    }
}
