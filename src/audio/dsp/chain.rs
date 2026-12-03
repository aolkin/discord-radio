use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::frame::Frame;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::presets::SignalParameters;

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

impl From<&SignalParameters> for Vec<SignalProcessorStage> {
    fn from(value: &SignalParameters) -> Self {
        value
            .effects
            .iter()
            .map(SignalProcessorStage::new)
            .collect()
    }
}

impl FrameProcessor for Vec<SignalProcessorStage> {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        self.iter_mut()
            .fold(frame, |frame, stage| stage.process_frame(frame))
    }
}
