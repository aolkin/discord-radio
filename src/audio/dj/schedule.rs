use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
use anyhow::Context;
use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rrule::{Frequency, RRuleSet};
use serde::{Deserialize, Serialize};

const DEFAULT_START_YEAR: i32 = 2024;
const RECURRENCE_LIMIT: u16 = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub name: String,
    #[serde(default = "default_timezone")]
    pub timezone: Tz,
    #[serde(default)]
    pub triggers: Vec<Trigger>,
}

fn default_timezone() -> Tz {
    Tz::UTC
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trigger {
    pub rrule: String,
    pub command: ScheduleCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleCommand {
    SetConfig(ConfigureRequest),
}

impl std::fmt::Display for ScheduleCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetConfig(request) => write!(f, "set DJ config {:?}", request.config),
        }
    }
}

pub struct ScheduledEvent<'a> {
    pub time: DateTime<Tz>,
    pub trigger: &'a Trigger,
}

impl Trigger {
    fn rule_set(&self, timezone: Tz) -> anyhow::Result<RRuleSet> {
        // A fixed start keeps INTERVAL phases stable, and a recent one bounds the
        // iteration from it. A DTSTART in the rule replaces it.
        let start = timezone
            .with_ymd_and_hms(DEFAULT_START_YEAR, 1, 1, 0, 0, 0)
            .earliest()
            .with_context(|| format!("no midnight in {timezone}"))?;
        let rule_set = RRuleSet::new(start.with_timezone(&rrule::Tz::Tz(timezone)))
            .set_from_string(&self.rrule)
            .with_context(|| format!("invalid RRULE {:?}", self.rrule))?;
        // Finding an occurrence iterates every period since the start, which takes
        // seconds for a per-minute rule.
        if rule_set
            .get_rrule()
            .iter()
            .any(|rule| matches!(rule.get_freq(), Frequency::Secondly | Frequency::Minutely))
        {
            anyhow::bail!("RRULE {:?} repeats more often than hourly", self.rrule);
        }
        Ok(rule_set)
    }

    fn occurrences(
        &self,
        timezone: Tz,
        after: DateTime<Utc>,
        until: Option<DateTime<Utc>>,
        limit: u16,
    ) -> Vec<DateTime<Utc>> {
        let rule_set = match self.rule_set(timezone) {
            Ok(rule_set) => rule_set.after(after.with_timezone(&rrule::Tz::Tz(timezone))),
            Err(e) => {
                tracing::warn!("Skipping schedule trigger: {e:#}");
                return Vec::new();
            }
        };
        let rule_set = match until {
            Some(until) => rule_set.before(until.with_timezone(&rrule::Tz::Tz(timezone))),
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
            .filter_map(|trigger| {
                trigger
                    .occurrences(self.timezone, after, None, 2)
                    .into_iter()
                    .next()
            })
            .min()
    }

    pub fn due(&self, after: DateTime<Utc>, until: DateTime<Utc>) -> Vec<&Trigger> {
        self.triggers
            .iter()
            .flat_map(|trigger| {
                trigger
                    .occurrences(self.timezone, after, Some(until), RECURRENCE_LIMIT)
                    .into_iter()
                    .map(move |_| trigger)
            })
            .collect()
    }

    pub fn upcoming(&self, after: DateTime<Utc>, count: usize) -> Vec<ScheduledEvent<'_>> {
        let mut events: Vec<_> = self
            .triggers
            .iter()
            .flat_map(|trigger| {
                trigger
                    .occurrences(self.timezone, after, None, count as u16)
                    .into_iter()
                    .map(move |time| ScheduledEvent {
                        time: time.with_timezone(&self.timezone),
                        trigger,
                    })
            })
            .collect();
        events.sort_by_key(|event| event.time);
        events.truncate(count);
        events
    }
}

impl RegistryEntry for Schedule {
    const KIND: &'static str = "schedule";

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        for (index, trigger) in self.triggers.iter().enumerate() {
            trigger
                .rule_set(self.timezone)
                .with_context(|| format!("trigger {}", index + 1))?;
        }
        Ok(())
    }
}
