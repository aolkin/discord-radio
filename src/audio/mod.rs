use std::time::Duration;

pub mod codec;
pub mod connection;
pub mod dj;
pub mod dsp;
pub mod duration;
pub mod frame;
pub mod frame_counter;
pub mod helpers;
pub mod multitrack;
pub mod presets;
pub mod processor;
pub mod ramp;
pub mod sources;

pub const SAMPLE_RATE: u32 = 48000;
const NANOS_PER_SEC: u64 = 1_000_000_000;

pub fn duration_to_frames(duration: Duration) -> u64 {
    let rate = u64::from(SAMPLE_RATE);
    let whole = duration.as_secs().saturating_mul(rate);
    let partial = (u64::from(duration.subsec_nanos()) * rate + NANOS_PER_SEC / 2) / NANOS_PER_SEC;
    whole.saturating_add(partial)
}

pub fn ms_to_frames(ms: f64) -> u64 {
    (ms / 1000.0 * f64::from(SAMPLE_RATE)).round() as u64
}

pub fn frames_to_duration(frames: u64) -> Duration {
    let rate = u64::from(SAMPLE_RATE);
    let nanos = ((frames % rate) * NANOS_PER_SEC + rate / 2) / rate;
    Duration::new(frames / rate, nanos as u32)
}
