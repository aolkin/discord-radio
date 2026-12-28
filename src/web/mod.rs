use serenity::all::Http;
use std::sync::LazyLock;

pub mod activity_auth;
pub mod analysis_socket;
pub mod audio_stream;
pub mod error;
#[cfg(test)]
mod preview_fixtures;
pub mod public_server;
pub mod routes;
pub mod server;
pub mod state_snapshot;
pub mod waveform_socket;
pub mod websocket;

pub use public_server::run_public_server;
pub use server::run_portal_server;

/// Discord client for web routes; its ratelimiter is off so a ratelimited
/// request fails with 429 instead of waiting.
static HTTP: LazyLock<Http> = LazyLock::new(|| {
    serenity::all::HttpBuilder::new(crate::discord_token())
        .ratelimiter_disabled(true)
        .build()
});

pub fn http() -> &'static Http {
    &HTTP
}
