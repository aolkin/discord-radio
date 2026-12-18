use crate::audio::dj::announcement::Announcement;
use crate::audio::dj::config::registry::DJConfigRegistry;
use crate::audio::dj::config::signal_presets::SignalPresetEntry;
use crate::audio::dj::config::{
    AnnouncementEntry, ChannelStatusEntry, ConfiguredPlaylist, DurationRange, EntryPlaybackConfig,
    LoadedConfig, Order, Playback, PlaylistEntry, SegmentDefaults,
};
use crate::audio::dj::manager::{
    ADVANCE_RETRY_DELAY, DEFAULT_DJ_CONFIG, DJCommand, IdleRequest, TrackRequest, TtsMessageRequest,
};
use crate::audio::dj::schedule::{Schedule, ScheduleCommand, Trigger, TriggerQueue};
use crate::audio::dj::segments::{
    CommonSegmentPlaybackConfig, NoiseEntry, NoiseSegment, SegmentCtx,
};
use crate::audio::dj::segments::{Completed, Segment, TrackSegment, TtsOverrides, TtsSegment};
use crate::audio::dj::serde::{ShiftBack, deser_instant, ser_instant};
use crate::audio::dj::signal_preset::SignalPresetPlayback;
use crate::audio::dj::tiered::{TieredChange, TieredStateMachine, TieredValue, TimedValue};
use crate::audio::dj::weighted_choice::WeightedSelector;
use crate::audio::presets::SignalParameters;
use crate::audio::processor::ProcessorRef;
use crate::state::Data;
use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serenity::model::id::{ChannelId, GuildId};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::{RwLock, RwLockReadGuard, mpsc, watch};

#[derive(Debug, Serialize, Deserialize)]
pub struct SegmentContainer {
    pub segment: Box<dyn Segment>,
    #[serde(serialize_with = "ser_instant", deserialize_with = "deser_instant")]
    pub started_at: Instant,
    pub playlist: Option<String>,
    #[serde(default)]
    pub requested: bool,
}

impl SegmentContainer {
    fn new(segment: Box<dyn Segment>, playlist: Option<String>, requested: bool) -> Self {
        SegmentContainer {
            segment,
            started_at: Instant::now(),
            playlist,
            requested,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub fn completed(&self) -> Completed {
        self.segment.completed(self.elapsed())
    }

    pub async fn restore(&self, ctx: &SegmentCtx<'_>) -> anyhow::Result<()> {
        self.segment.restore(ctx, self.elapsed()).await
    }
}

impl Deref for SegmentContainer {
    type Target = dyn Segment;
    fn deref(&self) -> &Self::Target {
        &*self.segment
    }
}

impl<S: Segment + 'static> From<S> for SegmentContainer {
    fn from(segment: S) -> Self {
        (Box::new(segment) as Box<dyn Segment>).into()
    }
}

impl From<Box<dyn Segment>> for SegmentContainer {
    fn from(segment: Box<dyn Segment>) -> Self {
        SegmentContainer::new(segment, None, false)
    }
}

pub trait IntoRequested {
    fn into_requested(self) -> SegmentContainer;
}

impl<S: Segment + 'static> IntoRequested for S {
    fn into_requested(self) -> SegmentContainer {
        SegmentContainer::new(Box::new(self), None, true)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelStatus {
    Unmanaged,
    Fixed(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DJState {
    pub segment: SegmentContainer,
    pub signal_preset: TieredStateMachine<SignalPresetEntry, SignalPresetPlayback>,
    pub channel_status: TieredStateMachine<ChannelStatusEntry, ChannelStatus>,
    pub announcement: TieredStateMachine<AnnouncementEntry, Option<Announcement>>,
    #[serde(default)]
    pub announcement_channels: BTreeSet<ChannelId>,
    pub playlist_selector: WeightedSelector,
    pub entry_selectors: BTreeMap<String, WeightedSelector>,
    pub playing_playlist: Option<PlayingPlaylist>,
    pub config_name: String,
    #[serde(default)]
    pub schedule_name: Option<String>,
    pub schedule_run_through: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PlayingPlaylist {
    pub playlist: String,
    pub selector: WeightedSelector,
}

impl From<String> for PlayingPlaylist {
    fn from(playlist: String) -> Self {
        Self {
            playlist,
            selector: WeightedSelector::default(),
        }
    }
}

impl Default for DJState {
    fn default() -> Self {
        Self {
            segment: NoiseSegment::quiet(Duration::from_secs(1)).into(),
            signal_preset: TieredStateMachine::new(&SignalPresetEntry::default()),
            channel_status: TieredStateMachine::new(&ChannelStatusEntry::default()),
            announcement: TieredStateMachine::new(&AnnouncementEntry::default()),
            announcement_channels: BTreeSet::new(),
            playlist_selector: WeightedSelector::default(),
            entry_selectors: BTreeMap::new(),
            playing_playlist: None,
            config_name: DEFAULT_DJ_CONFIG.to_string(),
            schedule_name: None,
            schedule_run_through: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistProgress {
    pub played: usize,
    pub total: usize,
}

impl DJState {
    pub fn playlist_progress(&self, registry: &DJConfigRegistry) -> Option<PlaylistProgress> {
        let playing = self.playing_playlist.as_ref().filter(|playing| {
            self.segment.playlist.as_deref() == Some(playing.playlist.as_str())
        })?;
        let playlist = registry.playlists.get(&playing.playlist)?;
        Some(PlaylistProgress {
            played: playing.selector.played_count(),
            total: playlist.entries.len(),
        })
    }

    fn continuing_playlist<'a>(
        &self,
        playlists: &'a [ConfiguredPlaylist],
    ) -> Option<&'a ConfiguredPlaylist> {
        let playing = self.playing_playlist.as_ref()?;
        playlists.iter().find(|playlist| {
            playlist.file.name == playing.playlist && playlist.playback == Playback::All
        })
    }

    fn pick_entry<'a>(&mut self, playlist: &'a ConfiguredPlaylist) -> Option<&'a PlaylistEntry> {
        let selector = match playlist.playback {
            Playback::Single => {
                self.playing_playlist = None;
                self.entry_selectors
                    .entry(playlist.file.name.clone())
                    .or_default()
            }
            Playback::All => {
                let playing = self
                    .playing_playlist
                    .take_if(|playing| playing.playlist == playlist.file.name)
                    .unwrap_or_else(|| PlayingPlaylist::from(playlist.file.name.clone()));
                &mut self.playing_playlist.insert(playing).selector
            }
        };
        selector.choose(playlist.playback, playlist.order, &playlist.file.entries)
    }

    pub fn shift_back(&mut self, by: Duration) {
        self.segment.started_at.shift_back(by);
        self.signal_preset.shift_back(by);
        self.channel_status.shift_back(by);
    }

    fn apply_segment_playback(&mut self) {
        self.signal_preset
            .update_forced(self.segment.signal_preset().map(TimedValue::permanent));
        self.channel_status.update_forced(
            self.segment
                .channel_status()
                .map(|status| TimedValue::permanent(ChannelStatus::Fixed(status))),
        );
        self.announcement.update_forced(
            self.segment
                .announcement()
                .map(|announcement| TimedValue::permanent(Some(announcement))),
        );
    }

    pub fn signal_preset(&self) -> TieredValue<SignalPresetPlayback> {
        self.signal_preset.value()
    }

    pub fn channel_status(&self) -> TieredValue<ChannelStatus> {
        self.channel_status.value()
    }
}

pub struct DJStateMachine {
    state: Arc<RwLock<DJState>>,
    guild_id: GuildId,
    bot_state: Data,
    audio_processor: ProcessorRef,
    config: watch::Receiver<Arc<LoadedConfig>>,
    schedule: Option<watch::Receiver<Arc<Schedule>>>,
    triggers: Option<TriggerQueue>,
    /// An empty status is how Discord clears it.
    applied_channel_status: Option<String>,
    applied_preset: Option<Arc<SignalParameters>>,
}

impl DJStateMachine {
    pub async fn new(
        guild_id: GuildId,
        saved: Option<crate::persistence::DJState>,
        state: Arc<RwLock<DJState>>,
        mut config: watch::Receiver<Arc<LoadedConfig>>,
        schedule: Option<watch::Receiver<Arc<Schedule>>>,
        bot_state: Data,
        audio_processor: ProcessorRef,
    ) -> Self {
        let restored_state = match saved {
            Some(saved) => {
                let mut state_machine = saved.state_machine;
                if !saved.stopped
                    && let Some(state) = &mut state_machine
                {
                    state.shift_back(saved.saved_at.elapsed().unwrap_or_default());
                }
                state_machine
            }
            None => None,
        };

        let mut initial_state = restored_state.unwrap_or_default();
        initial_state.announcement.changed();

        let _ = initial_state
            .segment
            .restore(&SegmentCtx::new(&guild_id, bot_state, &audio_processor))
            .await
            .inspect_err(|e| tracing::warn!("Failed to restore segment: {e:#}"));

        *state.write().await = initial_state;

        let loaded = config.borrow_and_update().clone();
        tracing::info!("Starting DJ task with config {:?}", loaded.config.name);
        let mut state_machine = Self {
            state,
            guild_id,
            bot_state,
            audio_processor,
            config,
            schedule,
            triggers: None,
            applied_channel_status: None,
            applied_preset: Some(Arc::new(SignalParameters::default())),
        };
        state_machine.rebuild_triggers().await;
        state_machine.set_config(&loaded).await;
        state_machine
    }

    pub async fn run(mut self, mut command_rx: mpsc::Receiver<DJCommand>) {
        let bot_state = self.bot_state;

        'dj: loop {
            self.update_preset().await;
            self.update_channel_status().await;
            self.update_announcement().await;
            let (segment_changed, preset_due, channel_status_due) = {
                let state = self.current_state().await;
                (
                    state.segment.changed(),
                    state.signal_preset.completed(),
                    state.channel_status.completed(),
                )
            };
            self.persist_state(false).await;
            let mut config = self.config.clone();
            let mut schedule = self.schedule.clone();
            let schedule_wake = self.schedule_wake();

            let wake = tokio::select! {
                command = command_rx.recv() => Wake::Command(command),
                _ = self.state_completed() => Wake::StateCompleted,
                _ = segment_changed => Wake::SegmentChanged,
                _ = preset_due => Wake::PresetDue,
                _ = channel_status_due => Wake::ChannelStatusDue,
                Ok(()) = config.changed() => Wake::Config,
                _ = schedule_wake => Wake::Schedule,
                changed = schedule_changed(&mut schedule) => Wake::ScheduleChanged(changed),
            };
            self.run_due_triggers().await;

            match wake {
                Wake::Command(command) => {
                    let command = command.unwrap_or(DJCommand::Stop);
                    match self.handle_command(command).await {
                        Ok(true) => {
                            tracing::info!("DJ task stopped");
                            break 'dj;
                        }
                        Ok(false) => {}
                        Err(e) => tracing::error!("{e:#}"),
                    }
                }
                Wake::StateCompleted => {
                    let advanced = async {
                        let next_state = self.next_segment(None, bot_state).await?;
                        tracing::info!("DJ transitioning to state: {}", next_state.typetag_name());
                        self.enter_state(next_state, &bot_state).await
                    }
                    .await;
                    if let Err(e) = advanced {
                        tracing::error!("Failed to advance to next state: {e:#}");
                        tokio::time::sleep(ADVANCE_RETRY_DELAY).await;
                    }
                }
                Wake::SegmentChanged => self.state.write().await.apply_segment_playback(),
                Wake::PresetDue => self.state.write().await.signal_preset.advance(),
                Wake::ChannelStatusDue => self.state.write().await.channel_status.advance(),
                Wake::Config => {
                    let loaded = self.config.borrow_and_update().clone();
                    self.set_config(&loaded).await;
                }
                Wake::Schedule => {}
                Wake::ScheduleChanged(changed) => {
                    if changed.is_err() {
                        tracing::info!("DJ dropping its schedule because its channel closed");
                        self.set_schedule(None).await;
                    } else {
                        self.rebuild_triggers().await;
                    }
                }
            }
        }

        tracing::info!("DJ task terminated");
    }

    async fn set_schedule(&mut self, schedule: Option<watch::Receiver<Arc<Schedule>>>) {
        self.schedule = schedule;
        self.rebuild_triggers().await;
        let name = self
            .schedule
            .as_ref()
            .map(|schedule| schedule.borrow().name.clone());
        self.state.write().await.schedule_name = name;
    }

    async fn rebuild_triggers(&mut self) {
        let after = self.state.read().await.schedule_run_through;
        self.triggers = self
            .schedule
            .as_mut()
            .map(|schedule| TriggerQueue::new(schedule.borrow_and_update().clone(), after));
    }

    fn schedule_wake(&self) -> Completed {
        let Some(next) = self.triggers.as_ref().and_then(TriggerQueue::next_time) else {
            return Completed::never();
        };
        let until_next = (next - Utc::now()).to_std().unwrap_or_default();
        Completed::at(Instant::now() + until_next.min(MAX_SCHEDULE_SLEEP))
    }

    async fn run_due_triggers(&mut self) {
        let now = {
            let mut state = self.state.write().await;
            state.schedule_run_through = state.schedule_run_through.max(Utc::now());
            state.schedule_run_through
        };
        let Some(triggers) = &mut self.triggers else {
            return;
        };
        let schedule = triggers.schedule().clone();
        for index in triggers.pop_due(now) {
            self.run_trigger(&schedule, &schedule.triggers[index]).await;
        }
    }

    async fn run_trigger(&mut self, schedule: &Schedule, trigger: &Trigger) {
        let bot_state = self.bot_state;
        tracing::info!(
            "DJ running trigger of schedule {:?}: {}",
            schedule.name,
            trigger.command
        );
        let command = match &trigger.command {
            ScheduleCommand::SetConfig(request) => request.clone().into_command(bot_state),
        };
        let result = match command {
            Ok(command) => self.handle_command(command).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::error!(
                "Schedule {:?} trigger {}: {e:#}",
                schedule.name,
                trigger.command
            );
            return;
        }
        if let Some(metrics) = crate::metrics::get() {
            metrics.record_dj_schedule_event(
                self.guild_id.get(),
                &schedule.name,
                (&trigger.command).into(),
            );
        }
        bot_state
            .log_dj_activity(
                self.guild_id.get(),
                "schedule_trigger".to_string(),
                serde_json::json!({
                    "schedule": schedule.name,
                    "rrule": trigger.rrule,
                    "command": trigger.command,
                }),
            )
            .await;
    }

    async fn update_preset(&mut self) {
        let Some(TieredChange {
            previous,
            current: target,
        }) = self.state.write().await.signal_preset.changed()
        else {
            return;
        };
        let fade = match previous {
            None => Duration::ZERO,
            Some(previous) if target.tier <= previous.tier => target.value.fade_in(),
            Some(previous) => previous.value.fade_out(),
        };
        let processor_arc = self.audio_processor.clone();
        if let Some(new_preset) = self.bot_state.preset_manager.get(&target.value.name) {
            let mut processor = processor_arc.write().await;
            if self.applied_preset.as_ref() == Some(&new_preset) && !processor.is_edited() {
                return;
            }
            processor.start_preset_transition((*new_preset).clone(), fade);
            self.applied_preset = Some(new_preset.clone());

            tracing::info!(
                "DJ transitioning to preset '{}' over {:.1?}",
                target.value.name,
                fade,
            );
        }
    }

    async fn update_channel_status(&mut self) {
        let target = self.state.read().await.channel_status().value;
        match target {
            ChannelStatus::Unmanaged => self.applied_channel_status = None,
            ChannelStatus::Fixed(status) => self.apply_channel_status(status).await,
        }
    }

    async fn apply_channel_status(&mut self, target: String) {
        if self.applied_channel_status.as_ref() == Some(&target) {
            return;
        }
        let Some(channel_id) = self.bot_state.get_voice_channel_id(self.guild_id).await else {
            return;
        };

        match crate::http()
            .edit_voice_status(channel_id, &serde_json::json!({ "status": &target }), None)
            .await
        {
            Ok(_) => {
                tracing::debug!("Set voice channel status to {target:?}");
                self.applied_channel_status = Some(target)
            }
            Err(e) => tracing::warn!("Failed to set voice channel status: {e:#}"),
        }
    }

    async fn update_announcement(&mut self) {
        let (announcement, channels) = {
            let mut state = self.state.write().await;
            let Some(TieredChange {
                current:
                    TieredValue {
                        value: Some(announcement),
                        ..
                    },
                ..
            }) = state.announcement.changed()
            else {
                return;
            };
            (announcement, state.announcement_channels.clone())
        };
        if self
            .bot_state
            .get_voice_channel_id(self.guild_id)
            .await
            .is_none()
        {
            return;
        }
        for channel in channels {
            if let Err(e) = channel
                .say(crate::http(), announcement.message.clone())
                .await
            {
                tracing::warn!("Failed to send DJ announcement to channel {channel}: {e:#}");
            }
        }
    }

    async fn persist_state(&self, stopped: bool) {
        let current_state = self.current_state().await;
        let persist_state = crate::persistence::DJStateSnapshot {
            state_machine: &current_state,
            saved_at: SystemTime::now(),
            stopped,
        };
        if let Err(e) = self
            .bot_state
            .state_store
            .save_dj_state(self.guild_id, &persist_state)
            .await
        {
            tracing::warn!("Failed to persist DJ state: {e:#}");
        }
    }

    fn segment_ctx(&self) -> SegmentCtx<'_> {
        SegmentCtx::new(&self.guild_id, self.bot_state, &self.audio_processor)
    }

    pub async fn current_state(&self) -> RwLockReadGuard<'_, DJState> {
        self.state.read().await
    }

    pub async fn state_completed(&self) {
        self.current_state().await.segment.completed().await
    }

    pub async fn stop(&mut self, bot_state: &Data) {
        self.cleanup_current_state().await;
        let target = self.state.read().await.channel_status().value;
        if let ChannelStatus::Fixed(_) = target {
            self.apply_channel_status(String::new()).await;
        }

        bot_state
            .log_dj_activity(
                self.guild_id.get(),
                "stopped".to_string(),
                serde_json::json!({}),
            )
            .await;
    }

    /// Picks a segment from the playlist named `playlist_name`, or else from a playlist
    /// chosen by weight.
    async fn next_segment(
        &mut self,
        playlist_name: Option<&str>,
        bot_state: Data,
    ) -> anyhow::Result<SegmentContainer> {
        let named = playlist_name
            .map(|name| self.playlist_named(name))
            .transpose()?;
        let requested = playlist_name.is_some();
        let loaded = self.config.borrow().clone();
        let mut state = self.state.write().await;
        let first = match &named {
            Some(playlist) => {
                state.playing_playlist = None;
                Some(playlist)
            }
            None => state.continuing_playlist(&loaded.playlists),
        };
        let first_pick = first.and_then(|playlist| Some((playlist, state.pick_entry(playlist)?)));
        let (playlist, entry) = match first_pick {
            Some(picked) => picked,
            None => {
                state.playing_playlist = None;
                let Some(playlist) = state.playlist_selector.choose_weighted(&loaded.playlists)
                else {
                    return Ok(SegmentContainer::new(
                        Box::new(NoiseSegment::from_entry(
                            &DEFAULT_NOISE_PERIOD,
                            &SegmentDefaults::default(),
                        )),
                        None,
                        requested,
                    ));
                };
                let name = playlist.file.name.clone();
                let entry = state
                    .pick_entry(playlist)
                    .with_context(|| format!("playlist {name:?} has no entry to play"))?;
                (playlist, entry)
            }
        };
        drop(state);
        let segment = entry.segment(&playlist.segment_defaults, &bot_state).await;
        Ok(SegmentContainer::new(
            segment,
            Some(playlist.file.name.clone()),
            requested,
        ))
    }

    fn playlist_named(&self, name: &str) -> anyhow::Result<ConfiguredPlaylist> {
        if let Some(playlist) = self
            .config
            .borrow()
            .playlists
            .iter()
            .find(|playlist| playlist.file.name == name)
        {
            return Ok(playlist.clone());
        }
        let file = self.bot_state.dj_config_manager.playlists.require(name)?;
        Ok(ConfiguredPlaylist {
            weight: 0,
            playback: Playback::default(),
            order: Order::default(),
            segment_defaults: file.segment_defaults.clone(),
            file,
        })
    }

    async fn set_config(&mut self, LoadedConfig { config, playlists }: &LoadedConfig) {
        let mut state = self.state.write().await;
        state.config_name = config.name.clone();
        state
            .entry_selectors
            .retain(|name, _| playlists.iter().any(|playlist| playlist.file.name == *name));
        state.signal_preset.set_pool(&config.signal_presets);
        state.channel_status.set_pool(&config.channel_statuses);
    }

    pub async fn force_tts_message(
        &mut self,
        bot_state: &Data,
        request: TtsMessageRequest,
    ) -> anyhow::Result<()> {
        tracing::info!(
            "DJ force transitioning to TTS message with custom text: {}",
            request.message
        );
        let segment_defaults = request
            .playlist
            .as_deref()
            .map(|name| self.playlist_named(name))
            .transpose()?
            .map(|playlist| playlist.segment_defaults)
            .unwrap_or_default();
        let defaults = segment_defaults.tts_config();
        let loops = request
            .loops
            .unwrap_or_else(|| defaults.pick_loops(None, None)) as usize;
        let next_state = TtsSegment::new(
            request.message,
            request.volume.unwrap_or(1.0),
            loops,
            EntryPlaybackConfig::default(),
            TtsOverrides {
                encoding: request.encoding,
                channel_status_hint: None,
            },
            &segment_defaults,
            bot_state,
        )
        .into_requested();
        self.enter_state(next_state, bot_state).await
    }

    pub async fn force_track(&self, bot_state: &Data, request: TrackRequest) -> anyhow::Result<()> {
        tracing::info!("DJ force transitioning to track: {}", request.filename);
        let start_position = request
            .start_position
            .map(Duration::try_from_secs_f32)
            .transpose()?;
        let duration = match request.duration {
            Some(seconds) => Duration::try_from_secs_f32(seconds)?,
            None => bot_state
                .duration_cache
                .get_duration(&request.filename)
                .await
                .unwrap_or(Duration::from_secs(60)),
        };
        let next_state = TrackSegment::new(
            request.filename,
            request.volume.unwrap_or(1.0),
            start_position,
            duration,
            CommonSegmentPlaybackConfig::default(),
        )
        .into_requested();
        self.enter_state(next_state, bot_state).await
    }

    pub async fn force_idle(&self, bot_state: &Data, request: IdleRequest) -> anyhow::Result<()> {
        tracing::info!(
            "DJ force transitioning to idle with signal preset {:?} for {:?}s",
            request.signal_preset,
            request.duration
        );
        let duration = request
            .duration
            .map(Duration::try_from_secs_f32)
            .transpose()?;
        let next_state = match (request.signal_preset, duration) {
            (Some(signal_preset), duration) => NoiseSegment::new(
                duration,
                None,
                CommonSegmentPlaybackConfig {
                    signal_preset: Some(signal_preset.into()),
                    ..Default::default()
                },
            ),
            (None, Some(duration)) => NoiseSegment::quiet(duration),
            (None, None) => NoiseSegment::idle(),
        };
        self.enter_state(next_state.into_requested(), bot_state)
            .await
    }

    async fn enter_state(&self, segment: SegmentContainer, bot_state: &Data) -> anyhow::Result<()> {
        // Record the previous state before transitioning
        let from_state = self
            .current_state()
            .await
            .segment
            .typetag_name()
            .to_string();

        self.cleanup_current_state().await;

        segment.enter(&self.segment_ctx()).await?;

        let to_state = segment.typetag_name().to_string();
        let mut state = self.state.write().await;
        state.segment = segment;
        state.apply_segment_playback();
        drop(state);
        if let Some(metrics) = crate::metrics::get() {
            metrics.record_dj_state_transition(self.guild_id.get(), &from_state, &to_state);
        }

        self.log_state_transition(bot_state).await;

        Ok(())
    }

    async fn cleanup_current_state(&self) {
        let current = self.state.read().await;
        let segment = &current.segment;
        if let Some(metrics) = crate::metrics::get() {
            metrics.record_dj_state_duration(
                self.guild_id.get(),
                segment.typetag_name(),
                segment.signal_preset().as_ref().map(|p| p.name.as_str()),
                current.segment.started_at.elapsed(),
            );
        }
        segment.exit(&self.segment_ctx()).await;
    }

    /// Handle the command and return true if the DJ should be stopped
    pub async fn handle_command(&mut self, command: DJCommand) -> anyhow::Result<bool> {
        let bot_state = self.bot_state;
        let cmd_name: &'static str = (&command).into();
        let result = match command {
            DJCommand::ForceAdvance(playlist_name) => {
                async {
                    let next_state = self
                        .next_segment(playlist_name.as_deref(), bot_state)
                        .await?;
                    if playlist_name.is_none() {
                        bot_state
                            .log_dj_activity(
                                self.guild_id.get(),
                                "skip".to_string(),
                                serde_json::json!({}),
                            )
                            .await;
                    }
                    tracing::info!(
                        "DJ force transitioning to next segment: {}",
                        next_state.typetag_name()
                    );
                    self.enter_state(next_state, &bot_state).await
                }
                .await
            }
            DJCommand::ForceTtsMessage(request) => {
                self.force_tts_message(&bot_state, request).await
            }
            DJCommand::ForceTrack(request) => self.force_track(&bot_state, request).await,
            DJCommand::ForceIdle(request) => self.force_idle(&bot_state, request).await,
            DJCommand::Stop => {
                tracing::info!("Processing stop command for DJ");
                self.persist_state(true).await;
                self.stop(&bot_state).await;
                return Ok(true);
            }
            DJCommand::SetConfig(mut config) => {
                let loaded = config.borrow_and_update().clone();
                tracing::info!("DJ switching to config {:?}", loaded.config.name);
                self.config = config;
                self.set_config(&loaded).await;
                Ok(())
            }
            DJCommand::SetSchedule(schedule) => {
                tracing::info!(
                    "DJ switching to schedule {:?}",
                    schedule
                        .as_ref()
                        .map(|schedule| schedule.borrow().name.clone())
                );
                self.set_schedule(schedule).await;
                Ok(())
            }
            DJCommand::AddAnnouncementChannel(channel) => {
                tracing::info!("Adding DJ announcement channel {channel}");
                self.state
                    .write()
                    .await
                    .announcement_channels
                    .insert(channel);
                Ok(())
            }
            DJCommand::RemoveAnnouncementChannel(channel) => {
                tracing::info!("Removing DJ announcement channel {channel}");
                self.state
                    .write()
                    .await
                    .announcement_channels
                    .remove(&channel);
                Ok(())
            }
            DJCommand::SetSignalPreset(tier, preset) => {
                self.state.write().await.signal_preset.update(tier, preset);
                Ok(())
            }
            DJCommand::Sync(applied) => {
                let _ = applied.send(());
                Ok(())
            }
            DJCommand::SetChannelStatus(tier, status) => {
                self.state.write().await.channel_status.update(tier, status);
                Ok(())
            }
        };
        result
            .with_context(|| format!("DJ command {cmd_name} failed"))
            .map(|()| false)
    }

    async fn log_state_transition(&self, bot_state: &Data) {
        let state = self.state.read().await;
        let event_type = state.segment.typetag_name().to_string();
        let mut details = state.segment.loggable_properties();
        if let Some(details) = details.as_object_mut() {
            details.insert("requested".to_string(), state.segment.requested.into());
            details.insert(
                "signal_preset".to_string(),
                state
                    .segment
                    .signal_preset()
                    .map(|preset| preset.name)
                    .into(),
            );
            details.insert(
                "channel_status".to_string(),
                state.segment.channel_status().into(),
            );
            details.insert(
                "announcement".to_string(),
                state
                    .segment
                    .announcement()
                    .map(|announcement| announcement.message)
                    .into(),
            );
        }
        if let Some(playlist) = state.segment.playlist.as_deref()
            && let Some(details) = details.as_object_mut()
        {
            details.insert("playlist".to_string(), playlist.into());
            if let Some(progress) = state.playlist_progress(bot_state.dj_config_manager) {
                details.insert("playlist_played".to_string(), progress.played.into());
                details.insert("playlist_total".to_string(), progress.total.into());
            }
        }
        // Drop the read guard before awaiting the log write below so it isn't held
        // across unrelated file I/O.
        drop(state);

        bot_state
            .log_dj_activity(self.guild_id.get(), event_type, details)
            .await
    }
}

const MAX_SCHEDULE_SLEEP: Duration = Duration::from_secs(60);

enum Wake {
    Command(Option<DJCommand>),
    StateCompleted,
    SegmentChanged,
    PresetDue,
    ChannelStatusDue,
    Config,
    Schedule,
    ScheduleChanged(Result<(), watch::error::RecvError>),
}

async fn schedule_changed(
    schedule: &mut Option<watch::Receiver<Arc<Schedule>>>,
) -> Result<(), watch::error::RecvError> {
    match schedule {
        Some(schedule) => {
            schedule.changed().await?;
            Ok(())
        }
        None => std::future::pending().await,
    }
}

static DEFAULT_NOISE_PERIOD: LazyLock<NoiseEntry> = LazyLock::new(|| NoiseEntry {
    duration: DurationRange {
        min_duration_seconds: 2.0,
        max_duration_seconds: 2.0,
    },
    weight: 1,
    fade_duration_seconds: None,
    playback: EntryPlaybackConfig {
        signal_preset: Some("default".to_string()),
        ..Default::default()
    },
});
