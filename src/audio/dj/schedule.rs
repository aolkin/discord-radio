use crate::audio::dj::manager::ConfigureRequest;
use crate::audio::dj::recent_rrule;
use crate::bucket::registry::RegistryEntry;
use chrono::{DateTime, TimeDelta, Utc};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleCommand {
    SetConfig(ConfigureRequest),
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
        }
    }
}

const MAX_LATENESS: TimeDelta = TimeDelta::minutes(5);

// Holds each trigger's next occurrence, earliest first. A trigger more than
// MAX_LATENESS past its time is skipped instead of run, so a stalled DJ task or
// a clock jump does not fire a burst of old triggers. `run_through` is the
// latest time triggers were collected for; it never moves backwards, so a
// clock step back does not run a trigger twice.
pub struct TriggerQueue {
    schedule: Arc<Schedule>,
    pending: BinaryHeap<Reverse<(DateTime<Utc>, usize)>>,
    run_through: DateTime<Utc>,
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
        Self {
            schedule,
            pending,
            run_through: after,
        }
    }

    pub fn schedule(&self) -> &Arc<Schedule> {
        &self.schedule
    }

    pub fn run_through(&self) -> DateTime<Utc> {
        self.run_through
    }

    pub fn next_time(&self) -> Option<DateTime<Utc>> {
        self.pending.peek().map(|Reverse((time, _))| *time)
    }

    pub fn pop_due(&mut self, now: DateTime<Utc>) -> Vec<usize> {
        self.run_through = self.run_through.max(now);
        let now = self.run_through;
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
