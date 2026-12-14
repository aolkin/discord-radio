use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
use anyhow::Context;
use chrono::TimeZone;
use chrono_tz::Tz;
use rrule::{Frequency, RRuleSet};
use serde::{Deserialize, Serialize};

const DEFAULT_START_YEAR: i32 = 2024;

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

impl Trigger {
    fn rule_set(&self, timezone: Tz) -> anyhow::Result<RRuleSet> {
        // Without a DTSTART, the start only bounds where iteration begins.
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
        if !self.rrule.to_uppercase().contains("DTSTART")
            && rule_set
                .get_rrule()
                .iter()
                .any(|rule| rule.get_interval() > 1 || rule.get_count().is_some())
        {
            anyhow::bail!(
                "RRULE {:?} with INTERVAL or COUNT needs a DTSTART",
                self.rrule
            );
        }
        Ok(rule_set)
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
