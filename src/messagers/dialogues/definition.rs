use crate::bucket::registry::registry_entry;
use crate::messagers::games::{Condition, Declarations, RuleAction};
use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(custom(validate_dialogue))]
#[serde(deny_unknown_fields)]
pub struct DialogueDefinition {
    pub name: String,
    #[serde(flatten)]
    pub declarations: Arc<Declarations>,
    /// The text above the Start button, when the conversations are in direct messages.
    pub intro: String,
    /// A conversation begins at the first step.
    pub steps: Vec<Step>,
}

registry_entry!(DialogueDefinition, "dialogue");

fn validate_dialogue(dialogue: &DialogueDefinition, _: &()) -> garde::Result {
    dialogue
        .check()
        .map_err(|e| garde::Error::new(format!("{e:#}")))
}

impl DialogueDefinition {
    pub fn step(&self, id: &str) -> anyhow::Result<&Step> {
        self.steps
            .iter()
            .find(|step| step.id == id)
            .with_context(|| format!("there is no step '{id}'"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub actions: Vec<RuleAction>,
    #[serde(default)]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<TypedAnswer>,
    /// Where the portal's graph shows the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
}

impl Step {
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub answer: Answer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<RuleAction>,
    /// The id of the next step.
    pub goto: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedAnswer {
    pub label: String,
    pub answers: Vec<Answer>,
    pub no_match: String,
}
