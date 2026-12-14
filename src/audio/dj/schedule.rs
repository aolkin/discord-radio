use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
use anyhow::Context;
use chrono_tz::Tz;
use rrule::{Frequency, RRuleSet};
use serde::{Deserialize, Serialize};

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
        let mut has_start = false;
        let lines: Vec<String> = self
            .rrule
            .lines()
            .map(|line| {
                let line = line.trim_start();
                let upper = line.to_uppercase();
                if !upper.starts_with("DTSTART") {
                    return line.to_string();
                }
                has_start = true;
                if upper.contains("TZID=") || upper.ends_with('Z') {
                    return line.to_string();
                }
                format!("{};TZID={timezone}{}", &line[..7], &line[7..])
            })
            .collect();
        anyhow::ensure!(has_start, "RRULE {:?} needs a DTSTART", self.rrule);
        let rule_set: RRuleSet = lines
            .join("\n")
            .parse()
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
