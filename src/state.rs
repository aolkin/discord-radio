use crate::activity::ActivityManager;
use crate::audio::analysis::AnalysisFrame;
use crate::audio::analysis::waveform::WaveformHistory;
use crate::audio::connection::{AudioClock, connect_voice_channel};
use crate::audio::dj::config::registry::DJConfigRegistry;
use crate::audio::dj::manager::{DJCommand, DJManager};
use crate::audio::dj::tts::TtsEncodings;
use crate::audio::duration::DurationCache;
use crate::audio::multitrack::TrackManager;
use crate::audio::presets::SignalParameters;
use crate::audio::processor::{AudioProcessor, ProcessorRef};
use crate::bucket::FileResolver;
use crate::bucket::registry::JsonRegistry;
use crate::logging::JsonLogger;
use crate::messagers::dialogues::DialogueDefinition;
use crate::messagers::games::GameDefinition;
use crate::messagers::{
    ButtonPress, Messager, MessagerBinding, MessagerCommand, MessagerHandle, MessagerRunner,
    MessagerStatus,
};
use crate::persistence::StateStore;
use crate::schedule::Schedule;
use crate::schedule::choices::ScheduleChoices;
use anyhow::{Context as _, anyhow, bail};
use serde::Serialize;
use serenity::all::{ChannelId, UserId};
use serenity::model::id::GuildId;
use songbird::Songbird;
use std::collections::{BTreeMap, HashMap};
use std::fmt::{Debug, Formatter};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::{self, Receiver};
use tokio::sync::{Mutex, RwLock, SetOnce, watch};

pub type Data = &'static BotState;

#[derive(Debug, Serialize)]
pub struct MessageRole {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MessageActivity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_name: Option<String>,
    pub author_id: u64,
    pub author: String,
    pub roles: Vec<MessageRole>,
    pub content: String,
}

#[derive(Debug, thiserror::Error)]
#[error("guild {0} is not active")]
pub struct GuildInactive(pub GuildId);

#[derive(Clone)]
pub struct GuildRadio {
    pub audio_processor: ProcessorRef,
    opus_stream: broadcast::Sender<Vec<u8>>,
    analysis_stream: broadcast::Sender<AnalysisFrame>,
    waveform_history: watch::Receiver<WaveformHistory>,
    pub track_manager: Arc<TrackManager>,
    pub dj_manager: Arc<DJManager>,
    audio_clock: Arc<StdMutex<Option<AudioClock>>>,
}

impl GuildRadio {
    async fn stop_clock(&self) -> bool {
        let Some(clock) = self.audio_clock.lock().unwrap().take() else {
            return false;
        };
        clock.stop().await;
        true
    }

    fn start_clock(&self, guild_id: GuildId) {
        self.audio_clock
            .lock()
            .unwrap()
            .get_or_insert_with(|| AudioClock::start(guild_id, self.audio_processor.clone()));
    }
}

pub struct ListedMessager {
    pub guild_id: GuildId,
    pub channel_id: ChannelId,
    pub name: String,
    pub status: MessagerStatus,
}

pub struct BotState {
    pub songbird: Arc<Songbird>,
    pub state_store: Arc<dyn StateStore>,
    pub duration_cache: DurationCache,
    guilds: StdMutex<HashMap<GuildId, GuildRadio>>,
    lifecycles: StdMutex<HashMap<GuildId, Arc<Mutex<()>>>>,
    last_activity: StdMutex<HashMap<GuildId, Instant>>,
    pub preset_manager: JsonRegistry<SignalParameters>,
    pub schedules: JsonRegistry<Schedule>,
    pub games: JsonRegistry<GameDefinition>,
    pub dialogues: JsonRegistry<DialogueDefinition>,
    pub dj_config_manager: &'static DJConfigRegistry,
    pub activity_manager: ActivityManager,
    pub file_resolver: FileResolver,
    pub tts_encodings: TtsEncodings,
    pub bot_user_id: UserId,
    pub cache: OnceLock<Arc<serenity::cache::Cache>>,
    pub schedule_choices: ScheduleChoices,
    pub messagers: StdMutex<HashMap<ChannelId, BTreeMap<String, MessagerHandle>>>,
    pub restored: SetOnce<()>,
}

impl BotState {
    pub async fn new(
        file_resolver: FileResolver,
        state_store: Arc<dyn StateStore>,
        bot_user_id: UserId,
        songbird: Arc<Songbird>,
    ) -> Self {
        let preset_manager =
            JsonRegistry::from_storage("signal_presets/", file_resolver.clone()).await;
        let schedules = JsonRegistry::from_storage("schedules/", file_resolver.clone()).await;
        let games = JsonRegistry::from_storage("games/", file_resolver.clone()).await;
        let dialogues = JsonRegistry::from_storage("dialogues/", file_resolver.clone()).await;
        let dj_config_manager = DJConfigRegistry::from_storage(file_resolver.clone()).await;
        let default_scheme = if file_resolver.bucket().is_ok() {
            "s3://"
        } else {
            ""
        };
        let tts_encodings = TtsEncodings::new(
            JsonRegistry::from_storage("tts_encodings/", file_resolver.clone()).await,
            default_scheme,
        );
        Self {
            songbird,
            duration_cache: DurationCache::new(file_resolver.clone()),
            state_store: state_store.clone(),
            guilds: StdMutex::new(HashMap::new()),
            lifecycles: StdMutex::new(HashMap::new()),
            last_activity: StdMutex::new(HashMap::new()),
            preset_manager,
            schedules,
            games,
            dialogues,
            dj_config_manager,
            activity_manager: ActivityManager::new(state_store),
            file_resolver,
            tts_encodings,
            bot_user_id,
            cache: OnceLock::new(),
            schedule_choices: ScheduleChoices::default(),
            messagers: StdMutex::new(HashMap::new()),
            restored: SetOnce::new(),
        }
    }

    fn lifecycle(&self, guild_id: GuildId) -> Arc<Mutex<()>> {
        self.lifecycles
            .lock()
            .unwrap()
            .entry(guild_id)
            .or_default()
            .clone()
    }

    pub fn radio(&self, guild_id: GuildId) -> Option<GuildRadio> {
        self.guilds.lock().unwrap().get(&guild_id).cloned()
    }

    pub fn require_radio(&self, guild_id: GuildId) -> Result<GuildRadio, GuildInactive> {
        self.radio(guild_id).ok_or(GuildInactive(guild_id))
    }

    pub fn send_to_dj(&self, guild_id: GuildId, command: DJCommand) -> anyhow::Result<()> {
        if !self.require_radio(guild_id)?.dj_manager.send(command)? {
            bail!(GuildInactive(guild_id));
        }
        Ok(())
    }

    pub fn send_to_messagers(
        &self,
        channel_id: ChannelId,
        event: impl Into<MessagerCommand> + Clone,
    ) -> anyhow::Result<()> {
        if let Some(runners) = self.messagers.lock().unwrap().get(&channel_id) {
            for (name, runner) in runners {
                send_command(runner, channel_id, name, event.clone().into())?;
            }
        }
        Ok(())
    }

    /// A button of a direct message can belong to a messager of any channel.
    pub fn send_press(
        &self,
        guild_id: Option<GuildId>,
        channel_id: ChannelId,
        press: ButtonPress,
    ) -> anyhow::Result<()> {
        if guild_id.is_some() {
            return self.send_to_messagers(channel_id, press);
        }
        let channels: Vec<_> = self.messagers.lock().unwrap().keys().copied().collect();
        for channel_id in channels {
            if let Err(e) = self.send_to_messagers(channel_id, press.clone()) {
                tracing::error!("Failed to dispatch a button press: {e:#}");
            }
        }
        Ok(())
    }

    pub fn add_messager(
        &'static self,
        guild_id: GuildId,
        channel_id: ChannelId,
        name: String,
        handler: Box<dyn Messager>,
        active: bool,
    ) -> Option<anyhow::Result<()>> {
        let mut runners = self.messagers.lock().unwrap();
        let channel = runners.entry(channel_id).or_default();
        if channel.contains_key(&name) {
            return None;
        }
        let binding = MessagerBinding::new(guild_id, channel_id, name.clone(), handler);
        let runner = MessagerRunner::spawn(self, binding);
        let activated = if active {
            send_command(&runner, channel_id, &name, MessagerCommand::Activate(true))
        } else {
            Ok(())
        };
        channel.insert(name, runner);
        Some(activated)
    }

    pub fn update_messager(
        &self,
        channel_id: ChannelId,
        name: &str,
        command: MessagerCommand,
    ) -> Option<anyhow::Result<()>> {
        let runners = self.messagers.lock().unwrap();
        let runner = runners.get(&channel_id)?.get(name)?;
        Some(send_command(runner, channel_id, name, command))
    }

    pub fn turn_game(
        &self,
        guild_id: GuildId,
        channel_id: ChannelId,
        title: &str,
        active: bool,
    ) -> anyhow::Result<()> {
        let messagers = self.messagers.lock().unwrap();
        let runner = messagers
            .get(&channel_id)
            .and_then(|runners| runners.get(title))
            .filter(|runner| runner.guild_id == guild_id)
            .with_context(|| {
                format!("this server has no game named {title:?} in channel {channel_id}")
            })?;
        send_command(runner, channel_id, title, MessagerCommand::Activate(active))
    }

    pub async fn remove_messager(&self, channel_id: ChannelId, name: String) -> anyhow::Result<()> {
        let removed = self
            .messagers
            .lock()
            .unwrap()
            .get_mut(&channel_id)
            .and_then(|channel| channel.remove(&name));
        if let Some(runner) = removed {
            runner.task.abort();
            let _ = runner.task.await;
        }
        self.state_store.remove_messager(channel_id, &name).await
    }

    pub fn list_messagers(&self) -> Vec<ListedMessager> {
        self.messagers
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(channel_id, runners)| {
                runners.iter().map(|(name, runner)| ListedMessager {
                    guild_id: runner.guild_id,
                    channel_id: *channel_id,
                    name: name.clone(),
                    status: runner.status.borrow().clone(),
                })
            })
            .collect()
    }

    /// Every guild that has radio state, ordered by guild id.
    pub fn guild_radios(&self) -> Vec<(GuildId, GuildRadio)> {
        let mut guilds: Vec<_> = self
            .guilds
            .lock()
            .unwrap()
            .iter()
            .map(|(id, radio)| (*id, radio.clone()))
            .collect();
        guilds.sort_by_key(|(id, _)| *id);
        guilds
    }

    pub fn touch(&self, guild_id: GuildId) {
        self.last_activity
            .lock()
            .unwrap()
            .insert(guild_id, Instant::now());
    }

    pub fn listener_count(&self, guild_id: GuildId) -> usize {
        let Some(radio) = self.radio(guild_id) else {
            return 0;
        };
        radio.opus_stream.receiver_count()
    }

    pub fn opus_stream(&self, guild_id: GuildId) -> Option<Receiver<Vec<u8>>> {
        Some(self.radio(guild_id)?.opus_stream.subscribe())
    }

    pub fn analysis_stream(&self, guild_id: GuildId) -> Option<Receiver<AnalysisFrame>> {
        Some(self.radio(guild_id)?.analysis_stream.subscribe())
    }

    pub fn waveform_history(&self, guild_id: GuildId) -> Option<watch::Receiver<WaveformHistory>> {
        Some(self.radio(guild_id)?.waveform_history.clone())
    }

    pub fn channel_name(&self, guild_id: GuildId, channel_id: ChannelId) -> Option<String> {
        let cache = self.cache.get()?;
        let guild = cache.guild(guild_id)?;
        guild.channels.get(&channel_id).map(|c| c.name.clone())
    }

    /// Get the current voice channel ID for a guild
    pub async fn get_voice_channel_id(&self, guild_id: GuildId) -> Option<ChannelId> {
        let call_lock = self.songbird.get(guild_id)?;
        let call = call_lock.lock().await;
        call.current_channel().map(|id| ChannelId::new(id.0.get()))
    }

    pub async fn join_voice_channel(
        &'static self,
        guild_id: GuildId,
        channel_id: ChannelId,
    ) -> anyhow::Result<()> {
        let lifecycle = self.lifecycle(guild_id);
        let _lifecycle = lifecycle.lock().await;
        let (radio, loaded) = self.load_locked(guild_id).await?;
        let had_clock = radio.stop_clock().await;
        if let Err(e) = connect_voice_channel(
            &self.songbird,
            guild_id,
            channel_id,
            radio.audio_processor.clone(),
        )
        .await
        {
            if loaded {
                self.unload_locked(guild_id).await;
            } else if had_clock {
                if let Err(e) = self.songbird.remove(guild_id).await {
                    crate::metrics::record_discord_api_error(
                        Some(guild_id.get()),
                        "remove_voice_connection",
                    );
                    tracing::error!("Failed to remove voice connection: {e:#}");
                }
                radio.start_clock(guild_id);
            }
            return Err(e);
        }
        tracing::info!("Joined voice channel {}", channel_id);
        if let Err(e) = self
            .state_store
            .save_voice_channel(guild_id, channel_id)
            .await
        {
            tracing::error!("Failed to save voice channel: {e:#}");
        }
        Ok(())
    }

    pub async fn load(&'static self, guild_id: GuildId) -> anyhow::Result<(GuildRadio, bool)> {
        let lifecycle = self.lifecycle(guild_id);
        let _lifecycle = lifecycle.lock().await;
        self.load_locked(guild_id).await
    }

    async fn load_locked(&'static self, guild_id: GuildId) -> anyhow::Result<(GuildRadio, bool)> {
        self.touch(guild_id);
        if let Some(radio) = self.radio(guild_id) {
            return Ok((radio, false));
        }
        let processor = AudioProcessor::new();
        let opus_stream = processor.output.stream.clone();
        let analysis_stream = processor.analysis.stream.clone();
        let waveform_history = processor.waveform.history.subscribe();
        let audio_processor = Arc::new(RwLock::new(processor));
        let dj_manager = Arc::new(DJManager::new(guild_id, self, audio_processor.clone()));
        dj_manager.start().await.context("starting the DJ")?;
        let radio = GuildRadio {
            track_manager: Arc::new(TrackManager::new(guild_id, self, audio_processor.clone())),
            audio_processor,
            opus_stream,
            analysis_stream,
            waveform_history,
            dj_manager,
            audio_clock: Arc::default(),
        };
        if self.songbird.get(guild_id).is_none() {
            radio.start_clock(guild_id);
        }
        self.guilds.lock().unwrap().insert(guild_id, radio.clone());
        tracing::info!("Loaded guild");
        Ok((radio, true))
    }

    pub async fn unload(&self, guild_id: GuildId) {
        let lifecycle = self.lifecycle(guild_id);
        let _lifecycle = lifecycle.lock().await;
        self.unload_locked(guild_id).await;
    }

    pub async fn unload_if_idle(&self, guild_id: GuildId, timeout: Duration) {
        let lifecycle = self.lifecycle(guild_id);
        let _lifecycle = lifecycle.lock().await;
        if self.radio(guild_id).is_none()
            || self.get_voice_channel_id(guild_id).await.is_some()
            || self.listener_count(guild_id) > 0
        {
            return;
        }
        let touched_recently = self
            .last_activity
            .lock()
            .unwrap()
            .get(&guild_id)
            .is_some_and(|touched| touched.elapsed() < timeout);
        if touched_recently {
            return;
        }
        tracing::info!("Unloading idle guild");
        self.unload_locked(guild_id).await;
    }

    pub async fn leave_voice(&self, guild_id: GuildId) {
        let lifecycle = self.lifecycle(guild_id);
        let _lifecycle = lifecycle.lock().await;
        self.touch(guild_id);
        self.leave_voice_locked(guild_id).await;
        if let Some(radio) = self.radio(guild_id) {
            radio.start_clock(guild_id);
        }
    }

    async fn leave_voice_locked(&self, guild_id: GuildId) {
        if let Err(e) = self.state_store.remove_voice_channel(guild_id).await {
            tracing::error!("Failed to remove saved voice channel: {e:#}");
        }
        if self.songbird.get(guild_id).is_some()
            && let Err(e) = self.songbird.remove(guild_id).await
        {
            crate::metrics::record_discord_api_error(
                Some(guild_id.get()),
                "remove_voice_connection",
            );
            tracing::error!("Failed to remove voice connection: {e:#}");
        }
    }

    async fn unload_locked(&self, guild_id: GuildId) {
        let radio = self.guilds.lock().unwrap().remove(&guild_id);
        self.last_activity.lock().unwrap().remove(&guild_id);
        if let Some(radio) = &radio {
            radio.stop_clock().await;
        }
        self.leave_voice_locked(guild_id).await;
        let Some(radio) = radio else {
            return;
        };
        radio.dj_manager.stop().await;
        tracing::info!("Unloaded guild");
    }

    pub async fn saved_voice_channel(&self, guild_id: GuildId) -> Option<ChannelId> {
        match self.state_store.load_voice_channels().await {
            Ok(channels) => channels.get(&guild_id).copied(),
            Err(e) => {
                tracing::error!("Failed to load saved voice channels: {e:#}");
                None
            }
        }
    }

    pub async fn auto_voice_channel(&self, guild_id: GuildId) -> Option<ChannelId> {
        match self.state_store.load_auto_voice_channels().await {
            Ok(channels) => channels.get(&guild_id).copied(),
            Err(e) => {
                tracing::error!("Failed to load auto mode channels: {e:#}");
                None
            }
        }
    }

    pub async fn set_auto_voice_channel(
        &self,
        guild_id: GuildId,
        channel_id: Option<ChannelId>,
    ) -> anyhow::Result<()> {
        match channel_id {
            Some(channel_id) => self
                .state_store
                .save_auto_voice_channel(guild_id, channel_id)
                .await
                .context("saving the auto mode channel"),
            None => self
                .state_store
                .remove_auto_voice_channel(guild_id)
                .await
                .context("removing the auto mode channel"),
        }
    }

    /// Count the guilds with a Call that is in a voice channel
    pub async fn voice_connection_count(&self) -> usize {
        let mut count = 0;
        for (_, call_lock) in self.songbird.iter() {
            if call_lock.lock().await.current_channel().is_some() {
                count += 1;
            }
        }
        count
    }

    /// Log a member activity event
    pub async fn log_member_activity(
        &self,
        guild_id: u64,
        user_id: u64,
        username: &str,
        nickname: Option<&str>,
        action: &str,
        channel_id: Option<u64>,
    ) {
        #[derive(Serialize)]
        struct MemberActivityEntry {
            timestamp: String,
            user_id: u64,
            username: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            nickname: Option<String>,
            action: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            channel_id: Option<u64>,
        }

        let log_path = self
            .state_store
            .guild_logs_dir(guild_id)
            .join("members.jsonl");
        let logger = JsonLogger::new(log_path);

        let entry = MemberActivityEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            user_id,
            username: username.to_string(),
            nickname: nickname.map(|s| s.to_string()),
            action: action.to_string(),
            channel_id,
        };

        if let Err(e) = logger.log(&entry).await {
            tracing::error!("{e:#}");
        }
    }

    /// Log a DJ state transition event
    pub async fn log_dj_activity(
        &self,
        guild_id: u64,
        event_type: String,
        details: serde_json::Value,
    ) {
        #[derive(Serialize)]
        struct DJActivityEntry {
            timestamp: String,
            event_type: String,
            details: serde_json::Value,
        }

        let log_path = self.state_store.guild_logs_dir(guild_id).join("dj.jsonl");
        let logger = JsonLogger::new(log_path);

        let entry = DJActivityEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            event_type,
            details,
        };

        if let Err(e) = logger.log(&entry).await {
            tracing::error!("{e:#}");
        }
    }

    /// Log a guild message that mentions the bot
    pub async fn log_message_activity(&self, guild_id: u64, message: MessageActivity) {
        #[derive(Serialize)]
        struct MessageActivityEntry {
            timestamp: String,
            #[serde(flatten)]
            message: MessageActivity,
        }

        let log_path = self
            .state_store
            .guild_logs_dir(guild_id)
            .join("messages.jsonl");
        let logger = JsonLogger::new(log_path);

        let entry = MessageActivityEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            message,
        };

        if let Err(e) = logger.log(&entry).await {
            tracing::error!("{e:#}");
        }
    }
}

impl Debug for BotState {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotState")
            .field("content_path", &self.file_resolver.content_path())
            .field("state_store", &"<dyn StateStore>")
            .finish_non_exhaustive()
    }
}

impl axum::extract::FromRef<Data> for () {
    fn from_ref(_: &Data) -> Self {}
}

fn send_command(
    runner: &MessagerHandle,
    channel_id: ChannelId,
    name: &str,
    command: MessagerCommand,
) -> anyhow::Result<()> {
    runner
        .commands
        .send(command)
        .map_err(|_| anyhow!("The messager {name:?} in channel {channel_id} has stopped"))
}
