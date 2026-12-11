use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::ramp::{EDIT_RAMP_FRAMES, Ramp};

#[derive(Clone)]
pub struct SignalProcessorStage {
    processor: AnyProcessor,
    mix: Ramp,
}

impl Configurable for SignalProcessorStage {
    type Params = EffectEntry;

    fn new(entry: &EffectEntry, clock: &FrameCounter) -> Self {
        Self {
            processor: AnyProcessor::new(&entry.params, clock),
            mix: Ramp::steady(entry.mix, clock),
        }
    }

    fn update(&mut self, entry: &EffectEntry) {
        self.processor.update(&entry.params);
        self.mix.retarget(entry.mix, EDIT_RAMP_FRAMES);
    }
}

impl FrameProcessor for SignalProcessorStage {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let wet = self.processor.process_frame(frame);
        let mix = self.mix.current_value();
        if mix == 1.0 {
            return wet;
        }
        frame * (1.0 - mix) + wet * mix
    }
}

impl FrameProcessor for Vec<SignalProcessorStage> {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        self.iter_mut()
            .fold(frame, |frame, stage| stage.process_frame(frame))
    }
}
