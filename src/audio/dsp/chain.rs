use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::presets::SignalParameters;
use std::ops::DerefMut;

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
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let wet = self.processor.process_frame(frame);
        if self.mix == 1.0 {
            return wet;
        }
        [
            frame[0] * (1.0 - self.mix) + wet[0] * self.mix,
            frame[1] * (1.0 - self.mix) + wet[1] * self.mix,
        ]
    }
}

impl From<&SignalParameters> for Vec<SignalProcessorStage> {
    fn from(value: &SignalParameters) -> Self {
        value
            .effects
            .iter()
            .map(SignalProcessorStage::new)
            .collect()
    }
}

impl<T: FrameProcessor, C: DerefMut<Target = [T]>> FrameProcessor for C {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.iter_mut()
            .fold(frame, |frame, stage| stage.process_frame(frame))
    }
}
