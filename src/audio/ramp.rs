use crate::audio::frame_counter::FrameCounter;

pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub start: usize,
    pub end: usize,
    pub clock: FrameCounter,
}

impl Ramp {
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
