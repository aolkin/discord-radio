pub mod announcement;
pub mod config;
pub mod manager;
pub mod segments;
pub mod serde;
pub mod signal_preset;
pub mod state_machine;
pub mod tiered;
pub mod tts;
pub mod weighted_choice;

pub fn duration_from_secs(seconds: f32) -> anyhow::Result<std::time::Duration> {
    use anyhow::Context;
    let duration = std::time::Duration::try_from_secs_f32(seconds)
        .with_context(|| format!("invalid duration of {seconds} seconds"))?;
    std::time::Instant::now()
        .checked_add(duration)
        .with_context(|| format!("duration of {seconds} seconds is too long"))?;
    Ok(duration)
}
