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

pub const fn duration_to_frames(duration: Duration) -> u64 {
    (duration.as_secs_f64() * SAMPLE_RATE as f64).round() as u64
}

pub const fn secs_to_frames(secs: f64) -> u64 {
    (secs * SAMPLE_RATE as f64).round() as u64
}

pub const fn ms_to_frames(ms: f64) -> u64 {
    (ms / 1000.0 * SAMPLE_RATE as f64).round() as u64
}

pub const fn frames_to_duration(frames: u64) -> Duration {
    let rate = SAMPLE_RATE as u64;
    let nanos = ((frames % rate) * 1_000_000_000 + rate / 2) / rate;
    Duration::new(frames / rate, nanos as u32)
}
