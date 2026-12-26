use super::value::{StoredValues, Type};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::fmt::{Display, Formatter};
use strum::IntoEnumIterator as _;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameDefinition {
    pub name: String,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub vars: Vec<Var>,
    #[serde(default)]
    pub triggers: Vec<Trigger>,
}

impl GameDefinition {
    pub fn setting(&self, name: &str) -> Option<&Setting> {
        self.settings.iter().find(|setting| setting.name == name)
    }

    pub fn var(&self, name: &str) -> Option<&Var> {
        self.vars.iter().find(|var| var.name == name)
    }

    /// Finds the game value or message detail that braces in message text name.
    pub fn slot_named(&self, name: &str) -> Option<Slot> {
        if self.setting(name).is_some() {
            Some(Slot::Setting(name.to_string()))
        } else if self.var(name).is_some() {
            Some(Slot::Var(name.to_string()))
        } else {
            MessageDetail::iter()
                .find(|detail| detail.to_string() == name)
                .map(Slot::Message)
        }
    }

    pub fn initial_vars(&self) -> anyhow::Result<StoredValues> {
        self.vars
            .iter()
            .map(|var| Ok((var.name.clone(), var.initial()?)))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Json>,
}

impl Setting {
    pub fn default(&self) -> anyhow::Result<Json> {
        starting_value(&self.ty, self.default.as_ref())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Var {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<Json>,
}

impl Var {
    pub fn initial(&self) -> anyhow::Result<Json> {
        starting_value(&self.ty, self.initial.as_ref())
    }
}

fn starting_value(ty: &Type, declared: Option<&Json>) -> anyhow::Result<Json> {
    declared
        .map_or_else(|| Ok(ty.blank()), |json| ty.parse(json))?
        .to_json()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub on: TriggerKind,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    Message,
    TurnedOn,
    TurnedOff,
}

impl Display for TriggerKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Message => "player's message",
            Self::TurnedOn => "turned on",
            Self::TurnedOff => "turned off",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default)]
    pub join: Join,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<RuleAction>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Join {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub left: Slot,
    pub op: Comparison,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Slot>,
    #[serde(default)]
    pub not: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equals,
    MoreThan,
    LessThan,
    Contains,
    IsOneLetter,
    IsYes,
    IsEmpty,
}

impl Display for Comparison {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Equals => "equals",
            Self::MoreThan => "is more than",
            Self::LessThan => "is less than",
            Self::Contains => "contains",
            Self::IsOneLetter => "is one letter",
            Self::IsYes => "is yes",
            Self::IsEmpty => "is empty",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Value(Json),
    Setting(String),
    Var(String),
    Message(MessageDetail),
}

impl Display for Slot {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Value(json) => write!(f, "{json}"),
            Self::Setting(name) | Self::Var(name) => write!(f, "'{name}'"),
            Self::Message(detail) => write!(f, "'{detail}'"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, strum::Display, strum::EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum MessageDetail {
    #[strum(to_string = "message text")]
    Text,
}

impl MessageDetail {
    pub fn ty(self) -> Type {
        match self {
            Self::Text => Type::Text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleAction {
    Send {
        text: String,
        #[serde(default)]
        reply: bool,
    },
    React {
        emoji: Slot,
    },
    Set {
        var: String,
        value: Slot,
    },
    Increase {
        var: String,
        by: Slot,
    },
    // serde skips unknown fields on a variant without braces, even with deny_unknown_fields.
    TurnOff {},
}

#[derive(Debug, PartialEq)]
pub enum TextPart<'a> {
    Literal(&'a str),
    Name(&'a str),
}

pub fn text_parts(mut text: &str) -> Vec<TextPart<'_>> {
    let mut parts = Vec::new();
    while let Some((before, (name, after))) = text
        .split_once('{')
        .and_then(|(before, rest)| Some((before, rest.split_once('}')?)))
    {
        parts.push(TextPart::Literal(before));
        parts.push(TextPart::Name(name.trim()));
        text = after;
    }
    parts.push(TextPart::Literal(text));
    parts
}
