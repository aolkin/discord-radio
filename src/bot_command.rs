use crate::audio::dj::manager::{
    AdvanceDjStateRequest, ChannelStatusRequest, ConfigureRequest, DJCommand, IdleRequest,
    SignalPresetRequest, TrackRequest, TtsMessageRequest,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::messagers::{MessagerCommand, MessagerSelection};
use crate::state::Data;
use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use serenity::model::id::{ChannelId, GuildId};

#[derive(Debug, Clone, Serialize, Deserialize, strum::IntoStaticStr)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum BotCommand {
    Dj(DjBotCommand),
    SendMessage(SendMessageRequest),
    VoiceChannel(VoiceChannelRequest),
    TriggerMessager(TriggerMessagerRequest),
    ActivateMessager(ActivateMessagerRequest),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub channel_id: ChannelId,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceChannelRequest {
    pub channel_id: Option<ChannelId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerMessagerRequest {
    pub channel_id: Option<ChannelId>,
    pub name: Option<String>,
    pub trigger: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivateMessagerRequest {
    pub channel_id: ChannelId,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, strum::IntoStaticStr)]
#[serde(tag = "type", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DjBotCommand {
    SetConfig(ConfigureRequest),
    Advance(AdvanceDjStateRequest),
    TtsMessage(TtsMessageRequest),
    PlayTrack(TrackRequest),
    ForceIdle(IdleRequest),
    SetSignalPreset(SignalPresetRequest),
    SetChannelStatus(ChannelStatusRequest),
}

impl std::fmt::Display for BotCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dj(command) => command.fmt(f),
            Self::SendMessage(request) => {
                write!(
                    f,
                    "send {:?} to channel {}",
                    request.content, request.channel_id
                )
            }
            Self::VoiceChannel(request) => match request.channel_id {
                Some(channel_id) => write!(f, "join voice channel {channel_id}"),
                None => write!(f, "leave voice"),
            },
            Self::TriggerMessager(request) => {
                write!(f, "send trigger {:?} to every game", request.trigger)?;
                if let Some(name) = &request.name {
                    write!(f, " named {name:?}")?;
                }
                if let Some(channel_id) = request.channel_id {
                    write!(f, " in channel {channel_id}")?;
                }
                Ok(())
            }
            Self::ActivateMessager(request) => write!(
                f,
                "{} game {:?} in channel {}",
                if request.active {
                    "activate"
                } else {
                    "deactivate"
                },
                request.name,
                request.channel_id
            ),
        }
    }
}

impl BotCommand {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Dj(command) => command.into(),
            command => command.into(),
        }
    }

    pub async fn run(&self, bot_state: Data, guild_id: GuildId) -> anyhow::Result<()> {
        match self {
            Self::Dj(command) => {
                let command = command.to_command(bot_state).await?;
                bot_state.send_to_dj(guild_id, command)
            }
            Self::SendMessage(request) => {
                request
                    .channel_id
                    .say(crate::http(), &request.content)
                    .await
                    .with_context(|| {
                        format!("sending a message to channel {}", request.channel_id)
                    })?;
                Ok(())
            }
            Self::VoiceChannel(request) => match request.channel_id {
                Some(channel_id) => bot_state
                    .join_voice_channel(guild_id, channel_id)
                    .await
                    .with_context(|| format!("joining voice channel {channel_id}")),
                None => {
                    bot_state.leave_voice(guild_id).await;
                    Ok(())
                }
            },
            Self::TriggerMessager(request) => {
                bot_state.send_messager_command(
                    MessagerSelection {
                        guild_id: Some(guild_id),
                        channel_id: request.channel_id,
                        name: request.name.as_deref(),
                    },
                    MessagerCommand::Trigger(request.trigger.clone()),
                )?;
                Ok(())
            }
            Self::ActivateMessager(request) => {
                let sent = bot_state.send_messager_command(
                    MessagerSelection {
                        guild_id: Some(guild_id),
                        channel_id: Some(request.channel_id),
                        name: Some(&request.name),
                    },
                    MessagerCommand::Activate(request.active),
                )?;
                ensure!(
                    sent > 0,
                    "this server has no game named {:?} in channel {}",
                    request.name,
                    request.channel_id
                );
                Ok(())
            }
        }
    }
}

impl std::fmt::Display for DjBotCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetConfig(request) => write!(f, "set DJ config {:?}", request.config),
            Self::Advance(request) => match &request.playlist {
                Some(playlist) => write!(f, "advance to playlist {playlist:?}"),
                None => write!(f, "advance"),
            },
            Self::TtsMessage(request) => write!(f, "say {:?}", request.message),
            Self::PlayTrack(request) => write!(f, "play track {:?}", request.filename),
            Self::ForceIdle(_) => write!(f, "go idle"),
            Self::SetSignalPreset(request) => match &request.preset {
                Some(preset) => write!(f, "set {:?} signal preset {preset:?}", request.tier),
                None => write!(f, "clear {:?} signal preset", request.tier),
            },
            Self::SetChannelStatus(request) => match &request.status {
                Some(ChannelStatus::Fixed(text)) => {
                    write!(f, "set {:?} channel status {text:?}", request.tier)
                }
                Some(ChannelStatus::Unmanaged) => {
                    write!(f, "leave {:?} channel status unmanaged", request.tier)
                }
                None => write!(f, "clear {:?} channel status", request.tier),
            },
        }
    }
}

impl DjBotCommand {
    pub async fn to_command(&self, bot_state: Data) -> anyhow::Result<DJCommand> {
        match self.clone() {
            Self::SetConfig(request) => request.into_command(bot_state),
            Self::Advance(request) => Ok(DJCommand::ForceAdvance(request.playlist)),
            Self::TtsMessage(request) => Ok(DJCommand::ForceTtsMessage(request)),
            Self::PlayTrack(request) => Ok(DJCommand::ForceTrack(request)),
            Self::ForceIdle(request) => Ok(DJCommand::ForceIdle(request)),
            Self::SetSignalPreset(request) => Ok(request.into()),
            Self::SetChannelStatus(request) => Ok(request.into()),
        }
    }
}
