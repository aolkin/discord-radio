use crate::audio::dj::config::LoadedConfig;
use crate::audio::dj::schedule::Schedule;
use crate::audio::dj::signal_preset::{SignalPresetPlayback, default_preset_fade};
use crate::audio::dj::state_machine::{ChannelStatus, DJState, DJStateMachine};
use crate::audio::dj::tiered::{ConfigurableTier, TimedValue};
use crate::audio::processor::ProcessorRef;
use crate::logging::guild_span;
use crate::state::Data;
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serenity::model::id::{ChannelId, GuildId};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{RwLock, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::Instrument;

pub const ADVANCE_RETRY_DELAY: Duration = Duration::from_millis(100);
const STOP_SEND_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(strum::IntoStaticStr)]
pub enum DJCommand {
    ForceAdvance(Option<String>),
    ForceTtsMessage(TtsMessageRequest),
    ForceTrack(TrackRequest),
    ForceIdle(IdleRequest),
    Stop,
    SetConfig(watch::Receiver<Arc<LoadedConfig>>),
    SetSchedule(Option<watch::Receiver<Arc<Schedule>>>),
    AddAnnouncementChannel(ChannelId),
    RemoveAnnouncementChannel(ChannelId),
    SetSignalPreset(ConfigurableTier, Option<TimedValue<SignalPresetPlayback>>),
    SetChannelStatus(ConfigurableTier, Option<TimedValue<ChannelStatus>>),
    Sync(oneshot::Sender<()>),
}

fn playlist_exists(playlist: &str, bot_state: &Data) -> garde::Result {
    bot_state
        .dj_config_manager
        .playlists
        .require(playlist)
        .map(drop)
        .map_err(|e| garde::Error::new(e.to_string()))
}

fn encoding_exists(encoding: &str, bot_state: &Data) -> garde::Result {
    bot_state
        .tts_encodings
        .encoder(encoding)
        .map(drop)
        .map_err(|e| garde::Error::new(e.to_string()))
}

fn preset_exists(preset: &str, bot_state: &Data) -> garde::Result {
    match bot_state.preset_manager.get(preset) {
        Some(_) => Ok(()),
        None => Err(garde::Error::new(format!(
            "signal preset {preset:?} not found"
        ))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(context(Data))]
pub struct AdvanceDjStateRequest {
    #[garde(inner(custom(playlist_exists)))]
    pub playlist: Option<String>,
}

/// A TTS message for the DJ to play, with TTS defaults from the playlist named
/// `playlist` when set. `volume`, `loops` and `encoding` replace the defaults when set.
#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(context(Data))]
pub struct TtsMessageRequest {
    pub message: String,
    pub volume: Option<f32>,
    pub loops: Option<u32>,
    #[garde(inner(custom(encoding_exists)))]
    pub encoding: Option<String>,
    #[garde(inner(custom(playlist_exists)))]
    pub playlist: Option<String>,
}

/// A track for the DJ to play. `start_position` and `duration` are in seconds.
#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct TrackRequest {
    pub filename: String,
    pub volume: Option<f32>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub start_position: Option<f32>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub duration: Option<f32>,
}

/// An idle segment for the DJ to enter, forcing `signal_preset` when set.
/// `duration` is in seconds; without it the segment never ends on its own.
#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(context(Data))]
pub struct IdleRequest {
    #[garde(inner(custom(preset_exists)))]
    pub signal_preset: Option<String>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub duration: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigureRequest {
    pub config: String,
}

impl ConfigureRequest {
    pub fn into_command(self, bot_state: Data) -> anyhow::Result<DJCommand> {
        let config = bot_state.dj_config_manager.subscribe(&self.config)?;
        Ok(DJCommand::SetConfig(config))
    }
}

/// Picks the schedule the DJ follows, or with `schedule` unset, stops following one.
#[derive(Debug, Deserialize)]
pub struct ScheduleRequest {
    pub schedule: Option<String>,
}

impl ScheduleRequest {
    pub fn into_command(self, bot_state: Data) -> anyhow::Result<DJCommand> {
        let schedule = self
            .schedule
            .map(|name| bot_state.dj_config_manager.subscribe_schedule(&name))
            .transpose()?;
        Ok(DJCommand::SetSchedule(schedule))
    }
}

/// Sets (or, with `preset` unset, clears) the signal preset of `tier`.
/// `fade_duration` and `duration` are in seconds and apply only when setting.
#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(context(Data))]
pub struct SignalPresetRequest {
    pub tier: ConfigurableTier,
    #[garde(inner(custom(preset_exists)))]
    pub preset: Option<String>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub fade_duration: Option<f32>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub duration: Option<f32>,
}

impl From<SignalPresetRequest> for DJCommand {
    fn from(request: SignalPresetRequest) -> Self {
        let fade = request
            .fade_duration
            .map(Duration::from_secs_f32)
            .or(default_preset_fade(request.tier));
        let duration = request.duration.map(Duration::from_secs_f32);
        let playback = request.preset.map(|name| {
            TimedValue::new(
                SignalPresetPlayback {
                    name,
                    fade_in_duration: fade,
                    fade_out_duration: fade,
                },
                duration,
            )
        });
        DJCommand::SetSignalPreset(request.tier, playback)
    }
}

/// Sets (or, with `status` unset, clears) the channel status of `tier`.
/// `duration` is in seconds and applies only when setting.
#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct ChannelStatusRequest {
    pub tier: ConfigurableTier,
    pub status: Option<ChannelStatus>,
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub duration: Option<f32>,
}

impl From<ChannelStatusRequest> for DJCommand {
    fn from(request: ChannelStatusRequest) -> Self {
        let duration = request.duration.map(Duration::from_secs_f32);
        let status = request
            .status
            .map(|status| TimedValue::new(status, duration));
        DJCommand::SetChannelStatus(request.tier, status)
    }
}

pub struct DJManager {
    state: Arc<RwLock<DJState>>,
    running: RwLock<Option<Running>>,
    guild_id: GuildId,
    bot_state: Data,
    audio_processor: ProcessorRef,
}

struct Running {
    task_handle: JoinHandle<()>,
    command_tx: mpsc::Sender<DJCommand>,
}

/// Marks a DJ command that was not sent because the DJ cannot take it right now.
#[derive(Debug, thiserror::Error)]
#[error("the DJ is busy")]
pub struct DjBusy;

impl DJManager {
    pub fn new(guild_id: GuildId, bot_state: Data, audio_processor: ProcessorRef) -> Self {
        Self {
            state: Arc::default(),
            running: RwLock::new(None),
            guild_id,
            bot_state,
            audio_processor,
        }
    }

    pub fn state(&self) -> Arc<RwLock<DJState>> {
        self.state.clone()
    }

    /// Sends `command` to the running task, returning false when none is running.
    /// Fails with [`DjBusy`] instead of waiting when the DJ is starting,
    /// stopping, or has a full command queue.
    pub fn send(&self, command: DJCommand) -> anyhow::Result<bool> {
        let running = self
            .running
            .try_read()
            .map_err(|_| DjBusy)
            .context("the DJ is starting or stopping")?;
        let Some(running) = running.as_ref() else {
            return Ok(false);
        };
        match running.command_tx.try_send(command) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => Err(DjBusy).context("the DJ command queue is full"),
            Err(TrySendError::Closed(_)) => bail!("the DJ task has exited"),
        }
    }

    fn spawn(
        &self,
        running: &mut Option<Running>,
        saved: Option<crate::persistence::DJState>,
    ) -> anyhow::Result<()> {
        let config_name = saved
            .as_ref()
            .and_then(|saved| saved.state_machine.as_ref())
            .map(|state| state.config_name.clone())
            .unwrap_or_else(|| DEFAULT_DJ_CONFIG.to_string());
        let config = self.bot_state.dj_config_manager.subscribe(&config_name)?;
        let schedule = saved
            .as_ref()
            .and_then(|saved| saved.state_machine.as_ref())
            .and_then(|state| state.schedule_name.as_deref())
            .and_then(|name| {
                self.bot_state
                    .dj_config_manager
                    .subscribe_schedule(name)
                    .inspect_err(|e| tracing::warn!("Running without a schedule: {e:#}"))
                    .ok()
            });
        let (command_tx, command_rx) = mpsc::channel(10);
        let guild_id = self.guild_id;
        let task_state = self.state.clone();
        let bot_state = self.bot_state;
        let audio_processor = self.audio_processor.clone();
        let span = guild_span!(root "dj", guild_id);
        let task_handle = tokio::spawn(
            async move {
                DJStateMachine::new(
                    guild_id,
                    saved,
                    task_state,
                    config,
                    schedule,
                    bot_state,
                    audio_processor,
                )
                .await
                .run(command_rx)
                .await;
            }
            .instrument(span),
        );
        *running = Some(Running {
            task_handle,
            command_tx,
        });
        Ok(())
    }

    pub async fn stop(&self) {
        let mut running = self.running.write().await;
        let Some(Running {
            mut task_handle,
            command_tx,
        }) = running.take()
        else {
            return;
        };
        if let Err(e) = command_tx
            .send_timeout(DJCommand::Stop, STOP_SEND_TIMEOUT)
            .await
        {
            tracing::warn!("Failed to send stop command to DJ task, aborting it: {e:#}");
            task_handle.abort();
            let _ = task_handle.await;
            return;
        }

        tracing::info!("Waiting for DJ graceful shutdown");
        tokio::select! {
            _ = &mut task_handle => {
                tracing::info!("DJ gracefully stopped");
            }
            _ = tokio::time::sleep(Duration::from_secs(5)) => {
                task_handle.abort();
                let _ = (&mut task_handle).await;
                tracing::warn!("DJ shutdown timeout, aborted the task");
            }
        }
    }

    /// Starts the DJ task if it is not running, resuming its saved state when
    /// there is one.
    pub async fn start(&self) -> anyhow::Result<()> {
        let mut running = self.running.write().await;
        if running.is_some() {
            return Ok(());
        }

        let saved = self
            .bot_state
            .state_store
            .load_dj_states()
            .await
            .context("loading saved DJ state")?
            .remove(&self.guild_id);

        tracing::info!("Starting DJ");
        self.spawn(&mut running, saved)
    }
}

pub const DEFAULT_DJ_CONFIG: &str = "default";
