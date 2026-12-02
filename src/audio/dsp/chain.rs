use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;

#[derive(Clone)]
struct Stage {
    processor: AnyProcessor,
    mix: f32,
}

impl Stage {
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

#[derive(Clone)]
pub struct RadioEffectChain {
    stages: Vec<Stage>,
}

impl RadioEffectChain {
    pub fn new(effects: &[EffectEntry]) -> Self {
        Self {
            stages: effects.iter().map(Stage::new).collect(),
        }
    }

    pub fn update(&mut self, index: usize, entry: &EffectEntry) {
        self.stages[index].update(entry);
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.stages
            .iter_mut()
            .fold(frame, |frame, stage| stage.process_frame(frame))
    }
}
