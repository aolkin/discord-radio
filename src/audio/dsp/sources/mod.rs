pub mod noise;

use crate::audio::dsp::{Configurable, EmptyParams, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::helpers::perceptual_level_to_amplitude;
use crate::audio::presets::SignalParameters;
use crate::bucket::registry::garde_error;
use noise::{
    BrownNoiseState as BrownNoise, PinkNoiseState as PinkNoise, WhiteNoiseState as WhiteNoise,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    entry: SourceEntry,
    amplitude: f32,
}

impl Configurable for SignalSourceStage {
    type Params = SourceEntry;

    fn new(entry: &SourceEntry) -> Self {
        Self {
            source: AnySource::new(&entry.params),
            entry: entry.clone(),
            amplitude: perceptual_level_to_amplitude(entry.level),
        }
    }

    fn update(&mut self, entry: &SourceEntry) {
        self.source.update(&entry.params);
        self.entry = entry.clone();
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

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SourceEdit {
    SetSource {
        name: String,
        #[serde(flatten)]
        entry: SourceEntry,
    },
    DeleteSource {
        name: String,
    },
}

#[derive(Clone)]
pub struct SignalSources {
    stages: BTreeMap<String, SignalSourceStage>,
}

impl SignalSources {
    pub fn apply(&mut self, edit: SourceEdit) -> anyhow::Result<()> {
        match edit {
            SourceEdit::SetSource { name, entry } => {
                garde::Validate::validate(&entry).map_err(garde_error)?;
                let reused = self.stages.remove(&name).and_then(|mut stage| {
                    stage.source.update(&entry.params).then(|| {
                        stage.amplitude = perceptual_level_to_amplitude(entry.level);
                        stage.entry = entry.clone();
                        stage
                    })
                });
                let stage = reused.unwrap_or_else(|| SignalSourceStage::new(&entry));
                self.stages.insert(name, stage);
            }
            SourceEdit::DeleteSource { name } => {
                self.stages.remove(&name);
            }
        }
        Ok(())
    }

    pub fn entries(&self) -> BTreeMap<String, SourceEntry> {
        self.stages
            .iter()
            .map(|(name, stage)| (name.clone(), stage.entry.clone()))
            .collect()
    }
}

impl From<&SignalParameters> for SignalSources {
    fn from(value: &SignalParameters) -> Self {
        Self {
            stages: value
                .sources
                .iter()
                .map(|(name, entry)| (name.clone(), SignalSourceStage::new(entry)))
                .collect(),
        }
    }
}

impl FrameProcessor<()> for SignalSources {
    fn process_frame(&mut self, _: ()) -> Frame {
        self.stages
            .values_mut()
            .fold(Frame::default(), |sum, stage| sum + stage.process_frame(()))
    }
}
