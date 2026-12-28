use super::utils::{read_json, write_json};
use super::{DJState, DJStateSnapshot, MultiTrackPlaybackState, StateStore};
use crate::messagers::MessagerBinding;
use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serenity::model::id::{ChannelId, GuildId};
use std::collections::HashMap;
use std::hash::Hash;
use std::marker::PhantomData;
use std::path::PathBuf;
use tokio::sync::Mutex;

struct PersistedMap<K, V> {
    base_path: PathBuf,
    filename: String,
    write: Mutex<()>,
    _phantom: PhantomData<(K, V)>,
}

impl<K, V> PersistedMap<K, V>
where
    K: Eq + Hash + serde::Serialize + serde::de::DeserializeOwned,
    V: serde::de::DeserializeOwned,
{
    fn new(base_path: PathBuf, filename: impl Into<String>) -> Self {
        Self {
            base_path,
            filename: filename.into(),
            write: Mutex::new(()),
            _phantom: PhantomData,
        }
    }

    fn path(&self) -> PathBuf {
        self.base_path.join(&self.filename)
    }

    async fn write(&self, data: &HashMap<K, serde_json::Value>) -> Result<()> {
        write_json(data, &self.path()).await
    }

    async fn read(&self) -> Result<HashMap<K, serde_json::Value>> {
        read_json(&self.path()).await
    }

    async fn insert<T: Serialize>(&self, key: K, value: T) -> Result<()> {
        let value = serde_json::to_value(&value)?;
        let _write = self.write.lock().await;
        let mut map = self.read().await?;
        map.insert(key, value);
        self.write(&map).await
    }

    async fn remove(&self, key: &K) -> Result<()> {
        let _write = self.write.lock().await;
        let mut map = self.read().await?;
        map.remove(key);
        self.write(&map).await
    }

    async fn load_all(&self) -> Result<HashMap<K, V>> {
        self.read().await.map(|values| {
            values
                .into_iter()
                .filter_map(|(k, v)| V::deserialize(&v).ok().map(|v| (k, v)))
                .collect()
        })
    }
}

pub struct FileStore {
    base_path: PathBuf,
    voice_channels: PersistedMap<GuildId, ChannelId>,
    multitrack_playbacks: PersistedMap<GuildId, MultiTrackPlaybackState>,
    dj_states: PersistedMap<GuildId, DJState>,
    messagers: PersistedMap<String, MessagerBinding>,
    guild_schedules: PersistedMap<GuildId, String>,
    auto_voice_channels: PersistedMap<GuildId, ChannelId>,
}

impl FileStore {
    pub fn new(base_path: PathBuf) -> Self {
        Self {
            voice_channels: PersistedMap::new(base_path.clone(), "voice_channels.json"),
            multitrack_playbacks: PersistedMap::new(base_path.clone(), "multitrack_playbacks.json"),
            dj_states: PersistedMap::new(base_path.clone(), "dj_states.json"),
            messagers: PersistedMap::new(base_path.clone(), "messagers.json"),
            guild_schedules: PersistedMap::new(base_path.clone(), "guild_schedules.json"),
            auto_voice_channels: PersistedMap::new(base_path.clone(), "auto_voice_channels.json"),
            base_path,
        }
    }

    fn schedule_run_through_path(&self) -> PathBuf {
        self.base_path.join("schedule_run_through.json")
    }

    fn activity_state_path(&self) -> PathBuf {
        self.base_path.join("activity_state.json")
    }
}

#[async_trait]
impl StateStore for FileStore {
    fn guild_logs_dir(&self, guild_id: u64) -> PathBuf {
        crate::logging::guild_logs_dir(&self.base_path, guild_id)
    }

    async fn save_voice_channel(&self, guild_id: GuildId, channel_id: ChannelId) -> Result<()> {
        self.voice_channels.insert(guild_id, &channel_id).await
    }

    async fn load_voice_channels(&self) -> Result<HashMap<GuildId, ChannelId>> {
        self.voice_channels.load_all().await
    }

    async fn remove_voice_channel(&self, guild_id: GuildId) -> Result<()> {
        self.voice_channels.remove(&guild_id).await
    }

    async fn save_multitrack_playback(
        &self,
        guild_id: GuildId,
        state: &MultiTrackPlaybackState,
    ) -> Result<()> {
        self.multitrack_playbacks.insert(guild_id, state).await
    }

    async fn load_multitrack_playbacks(&self) -> Result<HashMap<GuildId, MultiTrackPlaybackState>> {
        self.multitrack_playbacks.load_all().await
    }

    async fn save_dj_state(&self, guild_id: GuildId, state: &DJStateSnapshot) -> Result<()> {
        self.dj_states.insert(guild_id, state).await
    }

    async fn load_dj_states(&self) -> Result<HashMap<GuildId, DJState>> {
        self.dj_states.load_all().await
    }

    async fn save_messager(&self, binding: &MessagerBinding) -> Result<()> {
        self.messagers
            .insert(format!("{}/{}", binding.channel_id, binding.name), binding)
            .await
    }

    async fn load_messagers(&self) -> Result<Vec<MessagerBinding>> {
        Ok(self.messagers.load_all().await?.into_values().collect())
    }

    async fn remove_messager(&self, channel_id: ChannelId, name: &str) -> Result<()> {
        self.messagers.remove(&format!("{channel_id}/{name}")).await
    }

    async fn save_guild_schedule(&self, guild_id: GuildId, schedule: &str) -> Result<()> {
        self.guild_schedules.insert(guild_id, schedule).await
    }

    async fn remove_guild_schedule(&self, guild_id: GuildId) -> Result<()> {
        self.guild_schedules.remove(&guild_id).await
    }

    async fn load_guild_schedules(&self) -> Result<HashMap<GuildId, String>> {
        self.guild_schedules.load_all().await
    }

    async fn save_auto_voice_channel(
        &self,
        guild_id: GuildId,
        channel_id: ChannelId,
    ) -> Result<()> {
        self.auto_voice_channels.insert(guild_id, &channel_id).await
    }

    async fn remove_auto_voice_channel(&self, guild_id: GuildId) -> Result<()> {
        self.auto_voice_channels.remove(&guild_id).await
    }

    async fn load_auto_voice_channels(&self) -> Result<HashMap<GuildId, ChannelId>> {
        self.auto_voice_channels.load_all().await
    }

    async fn save_schedule_run_through(&self, run_through: DateTime<Utc>) -> Result<()> {
        write_json(&run_through, &self.schedule_run_through_path()).await
    }

    async fn load_schedule_run_through(&self) -> Result<Option<DateTime<Utc>>> {
        read_json(&self.schedule_run_through_path()).await
    }

    async fn save_activity_state(&self, state: Option<&super::ActivityState>) -> Result<()> {
        write_json(&state, &self.activity_state_path()).await
    }

    async fn load_activity_state(&self) -> Result<Option<super::ActivityState>> {
        read_json(&self.activity_state_path()).await
    }
}
