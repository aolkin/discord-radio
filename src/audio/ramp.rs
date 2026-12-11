use crate::audio::SAMPLE_RATE;
use crate::audio::frame_counter::FrameCounter;

pub const EDIT_RAMP_FRAMES: u64 = SAMPLE_RATE as u64 / 20;

#[derive(Clone)]
pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub start: u64,
    pub end: u64,
    pub clock: FrameCounter,
}

impl Ramp {
    pub fn steady(value: f32, clock: &FrameCounter) -> Self {
        Self {
            from: value,
            to: value,
            start: 0,
            end: 0,
            clock: clock.clone(),
        }
    }

    pub fn retarget(&mut self, to: f32, frames: u64) {
        let start = self.clock.get();
        self.from = self.current_value();
        self.to = to;
        self.start = start;
        self.end = start + frames;
    }

    pub fn current_value(&self) -> f32 {
        if self.start == self.end || self.is_done() {
            return self.to;
        }
        let elapsed = self.clock.get().saturating_sub(self.start);
        let progress = elapsed as f32 / (self.end - self.start) as f32;
        self.from + (self.to - self.from) * progress
    }

    pub fn is_done(&self) -> bool {
        self.clock.get() >= self.end
    }
}
