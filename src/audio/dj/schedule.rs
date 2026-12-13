use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
use chrono::{DateTime, Utc};
use rrule::RRuleSet;
use serde::{Deserialize, Serialize};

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

const RECURRENCE_LIMIT: u16 = 1000;

impl std::fmt::Display for ScheduleCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetConfig(request) => write!(f, "set DJ config {:?}", request.config),
        }
    }
}

impl Trigger {
    fn occurrences(
        &self,
        after: DateTime<Utc>,
        until: Option<DateTime<Utc>>,
        limit: u16,
    ) -> Vec<DateTime<Utc>> {
        let timezone = self.rrule.get_dt_start().timezone();
        let rule_set = self.rrule.clone().after(after.with_timezone(&timezone));
        let rule_set = match until {
            Some(until) => rule_set.before(until.with_timezone(&timezone)),
            None => rule_set,
        };
        rule_set
            .all(limit)
            .dates
            .into_iter()
            .map(|time| time.with_timezone(&Utc))
            .filter(|time| *time > after)
            .collect()
    }
}

impl Schedule {
    pub fn next_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.triggers
            .iter()
            .filter_map(|trigger| trigger.occurrences(after, None, 2).into_iter().next())
            .min()
    }

    pub fn due(&self, after: DateTime<Utc>, until: DateTime<Utc>) -> Vec<&Trigger> {
        self.triggers
            .iter()
            .flat_map(|trigger| {
                trigger
                    .occurrences(after, Some(until), RECURRENCE_LIMIT)
                    .into_iter()
                    .map(move |_| trigger)
            })
            .collect()
    }
}
