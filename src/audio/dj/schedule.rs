use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
use anyhow::Context;
use rrule::{Frequency, RRuleSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub name: String,
    #[serde(default)]
    pub triggers: Vec<Trigger>,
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
    fn rule_set(&self) -> anyhow::Result<RRuleSet> {
        let rule_set: RRuleSet = self
            .rrule
            .parse()
            .with_context(|| format!("invalid RRULE {:?}", self.rrule))?;
        anyhow::ensure!(
            !rule_set.get_dt_start().timezone().is_local(),
            "RRULE {:?} needs a DTSTART with a TZID or Z",
            self.rrule
        );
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
                .rule_set()
                .with_context(|| format!("trigger {}", index + 1))?;
        }
        Ok(())
    }
}
