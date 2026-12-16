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

pub fn duration_to_frames(duration: Duration) -> u64 {
    (duration.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u64
}

pub fn secs_to_frames(secs: f64) -> u64 {
    (secs * f64::from(SAMPLE_RATE)).round() as u64
}

pub fn ms_to_frames(ms: f64) -> u64 {
    (ms / 1000.0 * f64::from(SAMPLE_RATE)).round() as u64
}

pub fn frames_to_duration(frames: u64) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(SAMPLE_RATE))
}
