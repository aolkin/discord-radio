pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub start: u64,
    pub end: u64,
}

impl Ramp {
    pub fn current_value(&self, now: u64) -> f32 {
        if self.start == self.end || self.is_done(now) {
            return self.to;
        }
        let elapsed = now.saturating_sub(self.start);
        let progress = elapsed as f32 / (self.end - self.start) as f32;
        self.from + (self.to - self.from) * progress
    }

    pub fn is_done(&self, now: u64) -> bool {
        now >= self.end
    }
}
