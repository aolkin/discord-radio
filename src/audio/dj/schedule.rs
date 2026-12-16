use crate::audio::dj::manager::ConfigureRequest;
use crate::bucket::registry::RegistryEntry;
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
