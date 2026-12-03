pub mod noise;

use crate::audio::dsp::{Configurable, EmptyParams, FrameProcessor};
use crate::audio::helpers::perceptual_level_to_amplitude;
use crate::audio::presets::SignalParameters;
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
pub struct SignalSourceStage {
    source: AnySource,
    amplitude: f32,
}

impl Configurable for SignalSourceStage {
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

impl FrameProcessor<()> for SignalSourceStage {
    fn process_frame(&mut self, _: ()) -> [f32; 2] {
        if self.amplitude == 0.0 {
            return [0.0, 0.0];
        }
        let [left, right] = self.source.process_frame(());
        [left * self.amplitude, right * self.amplitude]
    }
}

impl From<&SignalParameters> for Vec<SignalSourceStage> {
    fn from(value: &SignalParameters) -> Self {
        value.sources.iter().map(SignalSourceStage::new).collect()
    }
}

impl FrameProcessor<()> for Vec<SignalSourceStage> {
    fn process_frame(&mut self, _: ()) -> [f32; 2] {
        self.iter_mut().fold([0.0, 0.0], |sum, stage| {
            let [left, right] = stage.process_frame(());
            [sum[0] + left, sum[1] + right]
        })
    }
}
