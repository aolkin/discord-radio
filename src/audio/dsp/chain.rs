use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::presets::EffectEntry;
use indexmap::IndexMap;

#[derive(Clone)]
pub struct RadioEffectChain {
    effects: IndexMap<String, AnyProcessor>,
}

impl RadioEffectChain {
    pub fn new(effects: &[EffectEntry]) -> Self {
        let mut chain = Self {
            effects: IndexMap::new(),
        };
        chain.apply(effects);
        chain
    }

    pub fn apply(&mut self, effects: &[EffectEntry]) {
        let mut previous = std::mem::take(&mut self.effects);
        self.effects = effects
            .iter()
            .map(|EffectEntry { name, effect }| {
                let processor = match previous.swap_remove(name) {
                    Some(mut processor) => {
                        processor.update(effect);
                        processor
                    }
                    None => AnyProcessor::new(effect),
                };
                (name.clone(), processor)
            })
            .collect();
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.effects
            .values_mut()
            .fold(frame, |frame, processor| processor.process_frame(frame))
    }
}
