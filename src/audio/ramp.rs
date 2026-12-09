pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub start: u64,
    pub end: u64,
}

impl Ramp {
    pub fn value_at(&self, frame: u64) -> f32 {
        if self.start == self.end || self.is_done(frame) {
            return self.to;
        }
        let elapsed = frame.saturating_sub(self.start);
        let progress = elapsed as f32 / (self.end - self.start) as f32;
        self.from + (self.to - self.from) * progress
    }

    pub fn is_done(&self, frame: u64) -> bool {
        frame >= self.end
    }
}
