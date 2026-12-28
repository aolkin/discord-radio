use super::declarations::Declarations;
use super::formula::Formula;
use super::value::{Type, Value};
use crate::bucket::registry::registry_entry;
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(custom(validate_game))]
#[serde(deny_unknown_fields)]
pub struct GameDefinition {
    pub name: String,
    #[serde(flatten)]
    pub declarations: Arc<Declarations>,
    #[serde(default)]
    pub triggers: Vec<Trigger>,
}

registry_entry!(
    GameDefinition,
    "game",
    defaults = [include_str!("default_games/hidden-message.json")],
);

fn validate_game(game: &GameDefinition, _: &()) -> garde::Result {
    game.check()
        .map_err(|e| garde::Error::new(format!("{e:#}")))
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

impl Declared for Setting {
    fn name(&self) -> &str {
        &self.name
    }

    fn ty(&self) -> &Type {
        &self.ty
    }

    fn typed_start(&self) -> Option<&Json> {
        self.default.as_ref()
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
    /// All conversations of a dialogue have one value, instead of one each.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
}

impl Declared for Var {
    fn name(&self) -> &str {
        &self.name
    }

    fn ty(&self) -> &Type {
        &self.ty
    }

    fn typed_start(&self) -> Option<&Json> {
        self.initial.as_ref()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedValue {
    pub name: String,
    pub formula: Slot,
}

pub trait Declared {
    fn name(&self) -> &str;

    fn ty(&self) -> &Type;

    fn typed_start(&self) -> Option<&Json>;

    fn start(&self) -> anyhow::Result<Value> {
        self.typed_start()
            .map_or_else(|| Ok(self.ty().blank()), |json| self.ty().parse_typed(json))
    }
}

pub fn find<'a, T: Declared>(declared: &'a [T], name: &str) -> Option<&'a T> {
    declared.iter().find(|item| item.name() == name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub on: TriggerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Trigger {
    pub fn is_for_timer(&self, timer: &str) -> bool {
        self.on == TriggerKind::Timer && self.timer.as_deref() == Some(timer)
    }
}

impl Display for Trigger {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.on {
            TriggerKind::Message => "player's message",
            TriggerKind::Activated => "turned on",
            TriggerKind::Deactivated => "turned off",
            TriggerKind::Timer => {
                let timer = self.timer.as_deref().unwrap_or_default();
                return write!(f, "timer '{timer}' finishes");
            }
            TriggerKind::SettingsChanged => "settings change",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    Message,
    Activated,
    Deactivated,
    Timer,
    SettingsChanged,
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
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a condition has either a script, or a left value and a comparison"
)]
pub enum Condition {
    Script { script: String },
    Row(ConditionRow),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionRow {
    pub left: Slot,
    pub op: Comparison,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Slot>,
    #[serde(default)]
    pub not: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, strum::Display)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    #[strum(to_string = "equals")]
    Equals,
    #[strum(to_string = "matches")]
    Matches,
    #[strum(to_string = "is one of")]
    IsOneOf,
    #[strum(to_string = "is more than")]
    MoreThan,
    #[strum(to_string = "is less than")]
    LessThan,
    #[strum(to_string = "contains")]
    Contains,
    #[strum(to_string = "contains all of")]
    ContainsAllOf,
    #[strum(to_string = "is one letter")]
    IsOneLetter,
    #[strum(to_string = "is yes")]
    IsYes,
    #[strum(to_string = "is no")]
    IsNo,
    #[strum(to_string = "is empty")]
    IsEmpty,
}

impl Comparison {
    pub fn fits(self, left: &Type) -> bool {
        match self {
            Self::Equals => !matches!(left, Type::YesNo | Type::Time | Type::List(_)),
            Self::IsOneOf => Self::Equals.fits(left) && !left.is_number(),
            Self::MoreThan | Self::LessThan => left.is_number(),
            Self::Contains => matches!(left, Type::Text | Type::List(_)),
            Self::ContainsAllOf => matches!(left, Type::List(_)),
            Self::Matches | Self::IsOneLetter => *left == Type::Text,
            Self::IsYes | Self::IsNo => *left == Type::YesNo,
            Self::IsEmpty => !matches!(
                left,
                Type::Number | Type::Duration | Type::YesNo | Type::Choice(_)
            ),
        }
    }

    pub fn right_type(self, left: &Type) -> Option<Type> {
        match self {
            Self::Equals | Self::Matches | Self::Contains => Some(left.single().clone()),
            Self::IsOneOf => Some(Type::List(Box::new(left.clone()))),
            Self::ContainsAllOf => Some(left.clone()),
            Self::MoreThan | Self::LessThan => Some(Type::Number),
            Self::IsOneLetter | Self::IsYes | Self::IsNo | Self::IsEmpty => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Value(Json),
    Setting(String),
    Var(String),
    Named(String),
    Message(MessageDetail),
    Now,
    Formula(Formula),
    Script(Script),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub code: String,
    pub returns: Type,
}

impl Display for Slot {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Value(json) => write!(f, "{json}"),
            Self::Setting(name) | Self::Var(name) | Self::Named(name) => write!(f, "'{name}'"),
            Self::Message(detail) => write!(f, "'{detail}'"),
            Self::Now => f.write_str("now"),
            Self::Formula(formula) => write!(f, "'{}'", formula.op),
            Self::Script(_) => f.write_str("the script"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, strum::Display, strum::EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum MessageDetail {
    #[strum(to_string = "message text")]
    Text,
    #[strum(to_string = "message author")]
    Author,
    #[strum(to_string = "message mentions")]
    Mentions,
    #[strum(to_string = "replies to the bot")]
    RepliesToBot,
    #[strum(to_string = "changed setting")]
    ChangedSetting,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleAction {
    Send {
        text: String,
        #[serde(default)]
        reply: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    React {
        emoji: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    Unreact {
        emoji: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    Countdown {
        remaining: Slot,
        total: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    Command {
        command: String,
        #[serde(default)]
        fields: BTreeMap<String, Slot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    GiveRole {
        role: Slot,
        user: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    RemoveRole {
        role: Slot,
        user: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<Slot>,
    },
    Set {
        var: String,
        value: Slot,
    },
    Increase {
        var: String,
        by: Slot,
    },
    Add {
        var: String,
        value: Slot,
    },
    Remove {
        var: String,
        value: Slot,
    },
    Reset {
        var: String,
    },
    StartTimer {
        timer: String,
        seconds: Slot,
    },
    CancelTimer {
        timer: String,
    },
    If {
        condition: Condition,
        #[serde(default)]
        actions: Vec<RuleAction>,
    },
    Script {
        code: String,
    },
    Deactivate {},
}

impl RuleAction {
    pub fn needs_message(&self) -> Option<&'static str> {
        match self {
            Self::Send { reply: true, .. } => Some("a reply"),
            Self::React { .. } | Self::Unreact { .. } => Some("a reaction"),
            Self::Countdown { .. } => Some("a countdown"),
            _ => None,
        }
    }

    pub fn check_for_dialogue(&self) -> anyhow::Result<()> {
        ensure!(
            !matches!(self, Self::StartTimer { .. } | Self::CancelTimer { .. }),
            "a dialogue has no timers besides the timeout of a step"
        );
        Ok(())
    }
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
