use crate::audio::dj::manager::{
    AdvanceDjStateRequest, ChannelStatusRequest, ConfigureRequest, DJCommand, IdleRequest,
    SignalPresetRequest, TrackRequest, TtsMessageRequest,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::bucket::registry::registry_entry;
use crate::state::Data;
use anyhow::Context;
use chrono::{DateTime, TimeDelta, Utc};
use rrule::RRuleSet;
use serde::{Deserialize, Serialize};
use serenity::model::id::{ChannelId, GuildId};

pub mod choices;
pub mod due;
pub mod recent_rrule;
pub mod runner;

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct Schedule {
    pub name: String,
    #[serde(default)]
    #[garde(dive)]
    pub triggers: Vec<Trigger>,
}

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct Trigger {
    #[garde(custom(validate_rule))]
    pub rrule: RRuleSet,
    pub command: ScheduleCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize, strum::IntoStaticStr)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ScheduleCommand {
    Dj(DjScheduleCommand),
    SendMessage(SendMessageRequest),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub channel_id: ChannelId,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, strum::IntoStaticStr)]
#[serde(tag = "type", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DjScheduleCommand {
    SetConfig(ConfigureRequest),
    Advance(AdvanceDjStateRequest),
    TtsMessage(TtsMessageRequest),
    PlayTrack(TrackRequest),
    ForceIdle(IdleRequest),
    SetSignalPreset(SignalPresetRequest),
    SetChannelStatus(ChannelStatusRequest),
}

fn validate_rule(rule_set: &RRuleSet, _: &()) -> garde::Result {
    if rule_set.get_dt_start().timezone().is_local() {
        return Err(garde::Error::new("needs a DTSTART with a TZID or Z"));
    }
    Ok(())
}

registry_entry!(Schedule, "schedule");

impl std::fmt::Display for ScheduleCommand {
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
        }
    }
}

impl ScheduleCommand {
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
        }
    }
}

impl std::fmt::Display for DjScheduleCommand {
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

impl DjScheduleCommand {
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

pub struct ScheduledEvent<'a> {
    pub time: DateTime<rrule::Tz>,
    pub trigger: &'a Trigger,
}

impl Schedule {
    pub fn upcoming(&self, after: DateTime<Utc>, count: usize) -> Vec<ScheduledEvent<'_>> {
        let mut events: Vec<_> = self
            .triggers
            .iter()
            .flat_map(|trigger| {
                let timezone = trigger.rrule.get_dt_start().timezone();
                std::iter::successors(recent_rrule::next_from(&trigger.rrule, after), |time| {
                    recent_rrule::next_from(&trigger.rrule, *time + TimeDelta::nanoseconds(1))
                })
                .take(count)
                .map(move |time| ScheduledEvent {
                    time: time.with_timezone(&timezone),
                    trigger,
                })
            })
            .collect();
        events.sort_by_key(|event| event.time);
        events.truncate(count);
        events
    }
}
