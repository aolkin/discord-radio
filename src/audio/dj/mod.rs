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

pub fn duration_from_secs(seconds: f32) -> std::time::Duration {
    std::time::Duration::try_from_secs_f32(seconds)
        .ok()
        .filter(|duration| std::time::Instant::now().checked_add(*duration).is_some())
        .unwrap_or_default()
}
