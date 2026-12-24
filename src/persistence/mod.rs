mod file_store;
mod types;
mod utils;

use crate::messagers::MessagerBinding;
use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
pub use file_store::FileStore;
use serenity::model::id::{ChannelId, GuildId};
use std::collections::HashMap;
use std::path::PathBuf;
pub use types::{ActivityState, DJState, DJStateSnapshot, MultiTrackPlaybackState, TrackState};

#[async_trait]
pub trait StateStore: Send + Sync {
    fn guild_logs_dir(&self, guild_id: u64) -> PathBuf;

    async fn save_voice_channel(&self, guild_id: GuildId, channel_id: ChannelId) -> Result<()>;
    async fn load_voice_channels(&self) -> Result<HashMap<GuildId, ChannelId>>;
    async fn remove_voice_channel(&self, guild_id: GuildId) -> Result<()>;

    async fn save_multitrack_playback(
        &self,
        guild_id: GuildId,
        state: &MultiTrackPlaybackState,
    ) -> Result<()>;
    async fn load_multitrack_playbacks(&self) -> Result<HashMap<GuildId, MultiTrackPlaybackState>>;

    async fn save_dj_state(&self, guild_id: GuildId, state: &DJStateSnapshot) -> Result<()>;
    async fn load_dj_states(&self) -> Result<HashMap<GuildId, DJState>>;

    async fn save_messager(&self, binding: &MessagerBinding) -> Result<()>;
    async fn load_messagers(&self) -> Result<Vec<MessagerBinding>>;
    async fn remove_messager(&self, channel_id: ChannelId, name: &str) -> Result<()>;

    async fn save_guild_schedule(&self, guild_id: GuildId, schedule: &str) -> Result<()>;
    async fn remove_guild_schedule(&self, guild_id: GuildId) -> Result<()>;
    async fn load_guild_schedules(&self) -> Result<HashMap<GuildId, String>>;

    async fn save_auto_voice_channel(&self, guild_id: GuildId, channel_id: ChannelId)
    -> Result<()>;
    async fn remove_auto_voice_channel(&self, guild_id: GuildId) -> Result<()>;
    async fn load_auto_voice_channels(&self) -> Result<HashMap<GuildId, ChannelId>>;

    async fn save_schedule_run_through(&self, run_through: DateTime<Utc>) -> Result<()>;
    async fn load_schedule_run_through(&self) -> Result<Option<DateTime<Utc>>>;

    async fn save_activity_state(&self, state: Option<&ActivityState>) -> Result<()>;
    async fn load_activity_state(&self) -> Result<Option<ActivityState>>;
}
