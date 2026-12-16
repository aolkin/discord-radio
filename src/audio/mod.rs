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

const NANOS_PER_SEC: u128 = 1_000_000_000;

pub fn duration_to_frames(duration: std::time::Duration) -> u64 {
    let rate = u128::from(SAMPLE_RATE);
    ((duration.as_nanos() * rate + NANOS_PER_SEC / 2) / NANOS_PER_SEC) as u64
}

pub fn frames_to_duration(frames: u64) -> std::time::Duration {
    let rate = u64::from(SAMPLE_RATE);
    let secs = frames / rate;
    let nanos =
        (u128::from(frames % rate) * NANOS_PER_SEC + u128::from(rate) / 2) / u128::from(rate);
    std::time::Duration::new(secs, nanos as u32)
}
