use super::formula::Formula;
use super::value::{StoredValues, Type, Value};
use crate::bucket::registry::registry_entry;
use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
use strum::IntoEnumIterator as _;

#[derive(Debug, Clone, Serialize, Deserialize, garde::Validate)]
#[garde(allow_unvalidated)]
#[garde(custom(validate_game))]
#[serde(deny_unknown_fields)]
pub struct GameDefinition {
    pub name: String,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub vars: Vec<Var>,
    #[serde(default)]
    pub named: Vec<NamedValue>,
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

impl GameDefinition {
    pub fn setting(&self, name: &str) -> Option<&Setting> {
        find(&self.settings, name)
    }

    pub fn var(&self, name: &str) -> Option<&Var> {
        find(&self.vars, name)
    }

    pub fn named_value(&self, name: &str) -> anyhow::Result<&NamedValue> {
        self.named
            .iter()
            .find(|named| named.name == name)
            .with_context(|| format!("there is no named value '{name}'"))
    }

    pub fn slot_type(&self, slot: &Slot) -> anyhow::Result<Type> {
        match slot {
            Slot::Value(json) => Type::of_typed(json),
            Slot::Setting(name) => self
                .setting(name)
                .map(|setting| setting.ty.clone())
                .with_context(|| format!("there is no setting '{name}'")),
            Slot::Var(name) => self.var_type(name).cloned(),
            Slot::Named(name) => self
                .slot_type(&self.named_value(name)?.formula)
                .with_context(|| format!("named value '{name}'")),
            Slot::Formula(formula) => self.formula_type(formula),
            Slot::Message(detail) => Ok(self.detail_type(*detail)),
            Slot::Now => Ok(Type::Time),
            Slot::Script(script) => Ok(script.returns.clone()),
        }
    }

    fn detail_type(&self, detail: MessageDetail) -> Type {
        match detail {
            MessageDetail::Text => Type::Text,
            MessageDetail::Author => Type::User,
            MessageDetail::Mentions => Type::List(Box::new(Type::User)),
            MessageDetail::RepliesToBot => Type::YesNo,
            MessageDetail::ChangedSetting => Type::Choice(
                self.settings
                    .iter()
                    .map(|setting| setting.name.clone())
                    .collect(),
            ),
        }
    }

    pub fn var_type(&self, name: &str) -> anyhow::Result<&Type> {
        self.var(name)
            .map(|var| &var.ty)
            .with_context(|| format!("there is no var '{name}'"))
    }

    pub fn item_type(&self, var: &str) -> anyhow::Result<&Type> {
        match self.var_type(var)? {
            Type::List(item) => Ok(item),
            ty => bail!("'{var}' is {ty}, not a list"),
        }
    }

    pub fn slot_named(&self, name: &str) -> Option<Slot> {
        if self.setting(name).is_some() {
            Some(Slot::Setting(name.to_string()))
        } else if self.var(name).is_some() {
            Some(Slot::Var(name.to_string()))
        } else if self.named_value(name).is_ok() {
            Some(Slot::Named(name.to_string()))
        } else {
            MessageDetail::iter()
                .find(|detail| detail.to_string() == name)
                .map(Slot::Message)
        }
    }

    pub fn initial_vars(&self) -> anyhow::Result<StoredValues> {
        self.vars
            .iter()
            .map(|var| Ok((var.name.clone(), var.ty.to_json(&var.start()?)?)))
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

fn find<'a, T: Declared>(declared: &'a [T], name: &str) -> Option<&'a T> {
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
    Matches,
    IsOneOf,
    MoreThan,
    #[strum(to_string = "is less than")]
    LessThan,
    #[strum(to_string = "contains")]
    Contains,
    ContainsAllOf,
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

impl Display for Comparison {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Equals => "equals",
            Self::Matches => "matches",
            Self::IsOneOf => "is one of",
            Self::MoreThan => "is more than",
            Self::LessThan => "is less than",
            Self::Contains => "contains",
            Self::ContainsAllOf => "contains all of",
            Self::IsOneLetter => "is one letter",
            Self::IsYes => "is yes",
            Self::IsNo => "is no",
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
