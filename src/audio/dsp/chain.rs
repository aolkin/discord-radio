use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::EffectProcessor;
use crate::audio::presets::EffectEntry;

#[derive(Clone)]
pub struct RadioEffectChain {
    effects: Vec<(String, Box<dyn EffectProcessor>)>,
}

impl RadioEffectChain {
    pub fn new(effects: &[EffectEntry]) -> Self {
        let mut chain = Self {
            effects: Vec::new(),
        };
        chain.set_effects(effects);
        chain
    }

    pub fn set_effects(&mut self, effects: &[EffectEntry]) {
        // `SignalParameters::interpolate` owns fading and the chain only mirrors the list it gets.
        // During a fade that list keeps a leaving effect, at partly neutral params, until the fade
        // ends, and holds a name twice while its kind changes (old kind out, new kind in).
        let mut previous = std::mem::take(&mut self.effects);
        self.effects = effects
            .iter()
            .map(|EffectEntry { name, effect }| {
                // Reusing the processor keeps its state (filter history, LFO phase, noise
                // source), so a param change does not click. A processor no entry claims is
                // dropped: its fade-out has finished, or the list was set without a fade.
                let reused = previous
                    .iter_mut()
                    .position(|(old_name, processor)| {
                        old_name == name && processor.try_update(&**effect)
                    })
                    .map(|index| previous.remove(index).1);
                let processor = reused.unwrap_or_else(|| effect.processor());
                (name.clone(), processor)
            })
            .collect();
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.effects
            .iter_mut()
            .fold(frame, |frame, (_, processor)| {
                processor.process_frame(frame)
            })
    }
}
