use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;

#[derive(Clone)]
pub struct RadioEffectChain {
    effects: Vec<AnyProcessor>,
}

impl RadioEffectChain {
    pub fn new(effects: &[EffectEntry]) -> Self {
        Self {
            effects: effects
                .iter()
                .map(|entry| AnyProcessor::new(&entry.params))
                .collect(),
        }
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.effects
            .iter_mut()
            .fold(frame, |frame, processor| processor.process_frame(frame))
    }
}
