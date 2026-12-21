use crate::audio::dj::segments::Completed;
use crate::schedule::{Schedule, Trigger, recent_rrule};
use chrono::{DateTime, TimeDelta, Utc};
use serenity::model::id::GuildId;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub const MAX_LATENESS: TimeDelta = TimeDelta::minutes(5);

pub struct Due<'a> {
    pub time: DateTime<Utc>,
    pub guild_id: GuildId,
    pub schedule: &'a Schedule,
    pub trigger: &'a Trigger,
}

fn next_time(after: DateTime<Utc>) -> DateTime<Utc> {
    after + TimeDelta::nanoseconds(1)
}

pub fn next_deadline(
    schedules: &HashMap<GuildId, Arc<Schedule>>,
    after: DateTime<Utc>,
) -> Completed {
    let next = schedules
        .values()
        .flat_map(|schedule| &schedule.triggers)
        .filter_map(|trigger| recent_rrule::next_from(&trigger.rrule, next_time(after)))
        .min();
    match next {
        Some(next) => {
            Completed::at(Instant::now() + (next - Utc::now()).to_std().unwrap_or_default())
        }
        None => Completed::never(),
    }
}

pub fn due<'a>(
    schedules: &'a HashMap<GuildId, Arc<Schedule>>,
    after: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<Due<'a>> {
    let cutoff = now - MAX_LATENESS;
    let after = if after < cutoff {
        tracing::warn!("Scheduler lagged, missed schedules from {after} up to {cutoff}");
        cutoff
    } else {
        after
    };
    let mut due = Vec::new();
    for (guild_id, schedule) in schedules {
        for trigger in &schedule.triggers {
            let mut next = recent_rrule::next_from(&trigger.rrule, next_time(after));
            while let Some(time) = next
                && time <= now
            {
                due.push(Due {
                    time,
                    guild_id: *guild_id,
                    schedule,
                    trigger,
                });
                next = recent_rrule::next_from(&trigger.rrule, next_time(time));
            }
        }
    }
    due.sort_by_key(|due| (due.time, due.guild_id));
    due
}

#[cfg(test)]
mod tests;
