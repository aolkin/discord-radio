use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::{RegistryEntry, garde_error};
use rrule::{Frequency, RRuleSet};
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
    // Finding an occurrence iterates every period since the start, which takes
    // seconds for a per-minute rule.
    if rule_set
        .get_rrule()
        .iter()
        .any(|rule| matches!(rule.get_freq(), Frequency::Secondly | Frequency::Minutely))
    {
        return Err(garde::Error::new("repeats more often than hourly"));
    }
    Ok(())
}

impl RegistryEntry for Schedule {
    const KIND: &'static str = "schedule";

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}
