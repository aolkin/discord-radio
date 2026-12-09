use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub start: u64,
    pub end: u64,
    pub clock: Arc<AtomicU64>,
}

impl Ramp {
    pub fn current_value(&self) -> f32 {
        if self.start == self.end || self.is_done() {
            return self.to;
        }
        let elapsed = self
            .clock
            .load(Ordering::Relaxed)
            .saturating_sub(self.start);
        let progress = elapsed as f32 / (self.end - self.start) as f32;
        self.from + (self.to - self.from) * progress
    }

    pub fn is_done(&self) -> bool {
        self.clock.load(Ordering::Relaxed) >= self.end
    }
}
