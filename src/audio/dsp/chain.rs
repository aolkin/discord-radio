use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::presets::SignalParameters;
use std::collections::BTreeMap;
use std::mem::discriminant;

#[derive(Clone)]
pub struct SignalProcessorStage {
    processor: AnyProcessor,
    mix: f32,
}

impl Configurable for SignalProcessorStage {
    type Params = EffectEntry;

    fn new(entry: &EffectEntry) -> Self {
        Self {
            processor: AnyProcessor::new(&entry.params),
            mix: entry.mix,
        }
    }

    fn update(&mut self, entry: &EffectEntry) {
        self.processor.update(&entry.params);
        self.mix = entry.mix;
    }
}

impl FrameProcessor for SignalProcessorStage {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let wet = self.processor.process_frame(frame);
        if self.mix == 1.0 {
            return wet;
        }
        frame * (1.0 - self.mix) + wet * self.mix
    }
}

pub struct SignalChain {
    stages: BTreeMap<String, SignalProcessorStage>,
    order: Vec<String>,
}

impl SignalChain {
    pub fn apply(&mut self, from: &SignalParameters, to: &SignalParameters) {
        let mut previous = std::mem::take(&mut self.stages);
        for (name, entry) in &to.effects {
            let stage = match previous.remove(name) {
                Some(mut stage)
                    if discriminant(&from.effects[name].params) == discriminant(&entry.params) =>
                {
                    if from.effects[name] != *entry {
                        stage.update(entry);
                    }
                    stage
                }
                _ => SignalProcessorStage::new(entry),
            };
            self.stages.insert(name.clone(), stage);
        }
        self.order.clone_from(&to.chain);
    }
}

impl From<&SignalParameters> for SignalChain {
    fn from(value: &SignalParameters) -> Self {
        Self {
            stages: value
                .effects
                .iter()
                .map(|(name, entry)| (name.clone(), SignalProcessorStage::new(entry)))
                .collect(),
            order: value.chain.clone(),
        }
    }
}

impl FrameProcessor for SignalChain {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let stages = &mut self.stages;
        self.order
            .iter()
            .fold(frame, |frame, name| match stages.get_mut(name) {
                Some(stage) => stage.process_frame(frame),
                None => {
                    tracing::warn!("No stage for chain entry {name:?}");
                    frame
                }
            })
    }
}
