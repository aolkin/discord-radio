use crate::audio::dj::manager::{
    AdvanceDjStateRequest, ChannelStatusRequest, ConfigureRequest, DJCommand, IdleRequest,
    SignalPresetRequest, TrackRequest, TtsMessageRequest,
};
use crate::audio::dj::recent_rrule;
use crate::audio::dj::state_machine::ChannelStatus;
use crate::bucket::registry::RegistryEntry;
use crate::state::Data;
use chrono::{DateTime, TimeDelta, Utc};
use garde::Validate;
use rrule::RRuleSet;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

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
#[serde(tag = "type", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ScheduleCommand {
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

impl RegistryEntry for Schedule {
    const KIND: &'static str = "schedule";

    fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Display for ScheduleCommand {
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

impl ScheduleCommand {
    pub async fn to_command(&self, bot_state: Data) -> anyhow::Result<DJCommand> {
        match self.clone() {
            Self::SetConfig(request) => request.into_command(bot_state),
            Self::Advance(request) => {
                request.validate_with(&bot_state)?;
                Ok(DJCommand::ForceAdvance(request.playlist))
            }
            Self::TtsMessage(request) => {
                request.validate_with(&bot_state)?;
                Ok(DJCommand::ForceTtsMessage(request))
            }
            Self::PlayTrack(request) => {
                request.validate()?;
                bot_state.file_resolver.resolve(&request.filename).await?;
                Ok(DJCommand::ForceTrack(request))
            }
            Self::ForceIdle(request) => {
                request.validate_with(&bot_state)?;
                Ok(DJCommand::ForceIdle(request))
            }
            Self::SetSignalPreset(request) => {
                request.validate_with(&bot_state)?;
                Ok(request.into())
            }
            Self::SetChannelStatus(request) => {
                request.validate()?;
                Ok(request.into())
            }
        }
    }
}

pub struct ScheduledEvent<'a> {
    pub time: DateTime<rrule::Tz>,
    pub trigger: &'a Trigger,
}

const MAX_LATENESS: TimeDelta = TimeDelta::minutes(5);

// Holds each trigger's next occurrence, earliest first. A trigger more than
// MAX_LATENESS past its time is skipped instead of run, so a long stall or
// downtime does not fire a burst of old triggers.
pub struct TriggerQueue {
    schedule: Arc<Schedule>,
    pending: BinaryHeap<Reverse<(DateTime<Utc>, usize)>>,
}

impl TriggerQueue {
    pub fn new(schedule: Arc<Schedule>, after: DateTime<Utc>) -> Self {
        let pending = schedule
            .triggers
            .iter()
            .enumerate()
            .filter_map(|(index, trigger)| {
                let next =
                    recent_rrule::next_from(&trigger.rrule, after + TimeDelta::nanoseconds(1))?;
                Some(Reverse((next, index)))
            })
            .collect();
        Self { schedule, pending }
    }

    pub fn schedule(&self) -> &Arc<Schedule> {
        &self.schedule
    }

    pub fn next_time(&self) -> Option<DateTime<Utc>> {
        self.pending.peek().map(|Reverse((time, _))| *time)
    }

    pub fn pop_due(&mut self, now: DateTime<Utc>) -> Vec<usize> {
        let cutoff = now - MAX_LATENESS;
        let mut due = Vec::new();
        while let Some(&Reverse((time, index))) = self.pending.peek()
            && time <= now
        {
            self.pending.pop();
            if time < cutoff {
                tracing::warn!(
                    "Skipping trigger {index} of schedule {:?} due at {time}: more than {} minutes late",
                    self.schedule.name,
                    MAX_LATENESS.num_minutes()
                );
            } else {
                due.push(index);
            }
            let trigger = &self.schedule.triggers[index];
            if let Some(next) = recent_rrule::next_from(
                &trigger.rrule,
                (time + TimeDelta::nanoseconds(1)).max(cutoff),
            ) {
                self.pending.push(Reverse((next, index)));
            }
        }
        due
    }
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
