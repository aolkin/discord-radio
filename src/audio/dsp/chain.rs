use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::EffectProcessor;
use crate::audio::presets::{EffectEntry, SignalParameters};

#[derive(Clone)]
pub struct RadioEffectChain {
    effects: Vec<(String, Box<dyn EffectProcessor>)>,
}

impl RadioEffectChain {
    pub fn new(preset: &SignalParameters) -> Self {
        let mut chain = Self {
            effects: Vec::new(),
        };
        chain.update_preset(preset);
        chain
    }

    pub fn update_preset(&mut self, preset: &SignalParameters) {
        // During a fade the preset is an interpolated one: an effect leaving the preset stays in
        // the list until it reaches neutral, and a name that changes kind appears twice (old kind
        // fading out, new kind fading in), so the chain mirrors the list instead of tracking fades.
        let mut previous = std::mem::take(&mut self.effects);
        self.effects = preset
            .effects
            .iter()
            .map(|EffectEntry { name, effect }| {
                // Reusing the processor keeps its state (filter history, LFO phase, noise
                // source), so a param change does not click; anything left unclaimed is dropped.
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
