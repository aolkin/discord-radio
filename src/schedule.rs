use crate::bot_command::BotCommand;
use crate::bucket::registry::registry_entry;
use chrono::{DateTime, TimeDelta, Utc};
use rrule::RRuleSet;
use serde::{Deserialize, Serialize};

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
    pub command: BotCommand,
}

fn validate_rule(rule_set: &RRuleSet, _: &()) -> garde::Result {
    if rule_set.get_dt_start().timezone().is_local() {
        return Err(garde::Error::new("needs a DTSTART with a TZID or Z"));
    }
    Ok(())
}

registry_entry!(Schedule, "schedule");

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
