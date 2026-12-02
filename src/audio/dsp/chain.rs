use crate::audio::SAMPLE_RATE;
use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;

const MIX_RAMP_MS: f32 = 20.0;

#[derive(Clone)]
struct Stage {
    processor: AnyProcessor,
    mix: f32,
    target_mix: f32,
}

impl Stage {
    fn new(entry: &EffectEntry) -> Self {
        Self {
            processor: AnyProcessor::new(&entry.params),
            mix: entry.mix,
            target_mix: entry.mix,
        }
    }

    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let wet = self.processor.process_frame(frame);
        if self.mix == self.target_mix {
            if self.mix == 1.0 {
                return wet;
            }
        } else {
            let step = 1000.0 / (MIX_RAMP_MS * SAMPLE_RATE as f32);
            let gap = self.target_mix - self.mix;
            self.mix = if gap.abs() <= step {
                self.target_mix
            } else {
                self.mix + step.copysign(gap)
            };
        }
        let mix = self.mix;
        [
            frame[0] * (1.0 - mix) + wet[0] * mix,
            frame[1] * (1.0 - mix) + wet[1] * mix,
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
        let stage = &mut self.stages[index];
        stage.processor.update(&entry.params);
        stage.target_mix = entry.mix;
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.stages
            .iter_mut()
            .fold(frame, |frame, stage| stage.process_frame(frame))
    }
}
