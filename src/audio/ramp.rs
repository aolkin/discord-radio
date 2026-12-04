pub struct Ramp {
    from: f32,
    to: f32,
    start: u64,
    end: u64,
}

impl Ramp {
    pub fn new(from: f32, to: f32, start: u64, frames: u64) -> Self {
        Self {
            from,
            to,
            start,
            end: start + frames,
        }
    }

    pub fn value_at(&self, frame: u64) -> f32 {
        if self.start == self.end || self.is_done(frame) {
            return self.to;
        }
        let elapsed = frame.saturating_sub(self.start);
        let progress = elapsed as f32 / (self.end - self.start) as f32;
        self.from + (self.to - self.from) * progress
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn is_done(&self, frame: u64) -> bool {
        frame >= self.end
    }
}
