use anyhow::{Context as _, bail, ensure};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use serenity::model::channel::ReactionType;
use serenity::model::guild::Guild;
use serenity::model::id::{ChannelId, RoleId, UserId};
use std::collections::{BTreeMap, HashSet};
use std::fmt::{Display, Formatter};

pub type StoredValues = BTreeMap<String, Json>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, strum::Display)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    #[strum(to_string = "text")]
    Text,
    #[strum(to_string = "a number")]
    Number,
    #[strum(to_string = "a duration")]
    Duration,
    #[strum(to_string = "a yes/no value")]
    YesNo,
    #[strum(to_string = "a choice")]
    Choice(Vec<String>),
    #[strum(to_string = "a time")]
    Time,
    #[strum(to_string = "a user")]
    User,
    #[strum(to_string = "a role")]
    Role,
    #[strum(to_string = "a channel")]
    Channel,
    #[strum(to_string = "an emoji")]
    Emoji,
    #[strum(to_string = "a playlist")]
    Playlist,
    #[strum(to_string = "a list")]
    List(Box<Type>),
}

impl Type {
    pub fn is_number(&self) -> bool {
        matches!(self, Self::Number | Self::Duration)
    }

    fn is_text(&self) -> bool {
        matches!(self, Self::Text | Self::Choice(_) | Self::Emoji)
    }

    pub fn accepts(&self, other: &Self) -> bool {
        self == other
            || (self.is_number() && other.is_number())
            || (self.is_text() && other.is_text())
    }

    /// Whether both are the same type. Choices are, whatever their options.
    pub fn same_kind(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Choice(_), Self::Choice(_)) => true,
            (Self::List(item), Self::List(other)) => item.same_kind(other),
            _ => self == other,
        }
    }

    /// The type of a list's items, or the type itself when it is not a list.
    pub fn single(&self) -> &Self {
        match self {
            Self::List(item) => item,
            ty => ty,
        }
    }

    pub fn is_guild_value(&self) -> bool {
        matches!(self.single(), Self::User | Self::Role | Self::Channel)
    }

    pub fn takes_typed(&self) -> bool {
        !self.is_guild_value() && *self.single() != Self::Time
    }

    pub fn check_setting(&self) -> anyhow::Result<()> {
        let ty = self.single();
        ensure!(
            !matches!(ty, Self::Time | Self::User),
            "{ty} can only be a var"
        );
        self.check()
    }

    pub fn check_var(&self) -> anyhow::Result<()> {
        ensure!(
            !matches!(self.single(), Self::Choice(_)),
            "a choice can only be a setting"
        );
        self.check()
    }

    fn check(&self) -> anyhow::Result<()> {
        match self {
            Self::List(item) => {
                ensure!(!matches!(**item, Self::List(_)), "a list cannot hold lists");
                item.check()
            }
            Self::Choice(options) => {
                ensure!(!options.is_empty(), "a choice needs at least one option");
                let mut seen = HashSet::new();
                for option in options {
                    ensure!(!option.trim().is_empty(), "an option is empty");
                    ensure!(
                        seen.insert(comparable(option)),
                        "the option '{option}' is there twice"
                    );
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn blank(&self) -> Value {
        match self {
            Self::Text | Self::Emoji => Value::Text(String::new()),
            Self::Choice(options) => Value::Text(options.first().cloned().unwrap_or_default()),
            Self::Number | Self::Duration => Value::Number(0.0),
            Self::YesNo => Value::YesNo(false),
            Self::Time => Value::Time(None),
            Self::User => Value::User(None),
            Self::Role => Value::Role(None),
            Self::Channel => Value::Channel(None),
            Self::Playlist => Value::Playlist(None),
            Self::List(_) => Value::List(Vec::new()),
        }
    }

    pub fn of_typed(json: &Json) -> anyhow::Result<Self> {
        match json {
            Json::String(_) => Ok(Self::Text),
            Json::Number(_) => Ok(Self::Number),
            Json::Bool(_) => Ok(Self::YesNo),
            Json::Null | Json::Array(_) | Json::Object(_) => {
                bail!("{json} is not text, a number or a yes/no value")
            }
        }
    }

    pub fn parse_typed(&self, json: &Json) -> anyhow::Result<Value> {
        ensure!(self.takes_typed(), "{} cannot be typed in", self.single());
        match (self, json) {
            (Self::Emoji, Json::String(text)) if !text.trim().is_empty() => {
                standard_emoji(text)?;
            }
            (Self::List(item), Json::Array(items)) => {
                for json in items {
                    item.parse_typed(json)?;
                }
            }
            _ => {}
        }
        self.parse(json)
    }

    pub fn parse(&self, json: &Json) -> anyhow::Result<Value> {
        Ok(match (self, json) {
            (Self::Text, Json::String(text)) => Value::Text(text.clone()),
            (Self::Choice(options), Json::String(text)) => {
                ensure!(options.contains(text), "{json} is not one of the options");
                Value::Text(text.clone())
            }
            (Self::Emoji, Json::Null) => self.blank(),
            (Self::Emoji, Json::String(text)) => Value::Text(emoji_text(text)?),
            (Self::Number | Self::Duration, Json::Number(number)) => {
                Value::Number(number.as_f64().context("the number is too large")?)
            }
            (Self::YesNo, Json::Bool(yes)) => Value::YesNo(*yes),
            (Self::Time, Json::Null | Json::String(_)) => Value::Time(self.optional(json)?),
            (Self::User, Json::Null | Json::String(_)) => Value::User(self.optional(json)?),
            (Self::Role, Json::Null | Json::String(_)) => Value::Role(self.optional(json)?),
            (Self::Channel, Json::Null | Json::String(_)) => Value::Channel(self.optional(json)?),
            (Self::Playlist, Json::Null | Json::String(_)) => {
                let name: Option<String> = self.optional(json)?;
                Value::Playlist(name.filter(|name| !name.trim().is_empty()))
            }
            (Self::List(item), Json::Array(items)) => Value::List(
                items
                    .iter()
                    .map(|json| item.parse(json))
                    .collect::<anyhow::Result<_>>()?,
            ),
            _ => bail!("{json} is {}, not {self}", kind(json)),
        })
    }

    fn optional<T: DeserializeOwned>(&self, json: &Json) -> anyhow::Result<Option<T>> {
        Option::deserialize(json)
            .ok()
            .with_context(|| format!("{json} is not {self}"))
    }

    pub fn to_json(&self, value: &Value) -> anyhow::Result<Json> {
        Ok(match (self, value) {
            (Self::Text | Self::Choice(_), Value::Text(text)) => Json::from(text.as_str()),
            (Self::Emoji, Value::Text(text)) => {
                Json::from(Some(emoji_text(text)?).filter(|text| !text.is_empty()))
            }
            (Self::Number | Self::Duration, Value::Number(number)) => Json::from(finite(*number)?),
            (Self::YesNo, Value::YesNo(yes)) => Json::from(*yes),
            (Self::Time, Value::Time(time)) => serde_json::to_value(time)?,
            (Self::User, Value::User(id)) => serde_json::to_value(id)?,
            (Self::Role, Value::Role(id)) => serde_json::to_value(id)?,
            (Self::Channel, Value::Channel(id)) => serde_json::to_value(id)?,
            (Self::Playlist, Value::Playlist(name)) => Json::from(name.as_deref()),
            (Self::List(item), Value::List(values)) => {
                let items: Vec<Json> = values
                    .iter()
                    .map(|value| item.to_json(value))
                    .collect::<anyhow::Result<_>>()?;
                ensure!(!items.contains(&Json::Null), "an item of the list is empty");
                Json::from(items)
            }
            _ => bail!("'{value}' is not {self}"),
        })
    }

    pub fn check_guild(&self, value: &Value, guild: &Guild) -> anyhow::Result<()> {
        let known = match (self, value) {
            (Self::Role, Value::Role(Some(id))) => guild.roles.contains_key(id),
            (Self::Channel, Value::Channel(Some(id))) => guild.channels.contains_key(id),
            (Self::Emoji, Value::Text(text)) if !text.is_empty() => match emoji(text)? {
                ReactionType::Custom { id, .. } => guild.emojis.contains_key(&id),
                _ => true,
            },
            (Self::List(item), Value::List(values)) => {
                return values
                    .iter()
                    .try_for_each(|value| item.check_guild(value, guild));
            }
            _ => true,
        };
        ensure!(known, "'{value}' is not {self} of this server");
        Ok(())
    }
}

fn kind(json: &Json) -> &'static str {
    match json {
        Json::Null => "empty",
        Json::Bool(_) => "a yes/no value",
        Json::Number(_) => "a number",
        Json::String(_) => "text",
        Json::Array(_) => "a list",
        Json::Object(_) => "an object",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    YesNo(bool),
    Time(Option<DateTime<Utc>>),
    User(Option<UserId>),
    Role(Option<RoleId>),
    Channel(Option<ChannelId>),
    Playlist(Option<String>),
    List(Vec<Value>),
}

impl Value {
    pub fn number(&self) -> anyhow::Result<f64> {
        match self {
            Self::Number(number) => Ok(*number),
            _ => bail!("'{self}' is not a number"),
        }
    }

    pub fn text(&self) -> anyhow::Result<&str> {
        match self {
            Self::Text(text) => Ok(text),
            _ => bail!("'{self}' is not text"),
        }
    }

    pub fn yes_no(&self) -> anyhow::Result<bool> {
        match self {
            Self::YesNo(yes) => Ok(*yes),
            _ => bail!("'{self}' is not a yes/no value"),
        }
    }

    pub fn list(self) -> anyhow::Result<Vec<Self>> {
        match self {
            Self::List(items) => Ok(items),
            _ => bail!("'{self}' is not a list"),
        }
    }

    pub fn equals(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => comparable(left) == comparable(right),
            (Self::List(left), Self::List(right)) => {
                left.len() == right.len()
                    && left
                        .iter()
                        .zip(right)
                        .all(|(left, right)| left.equals(right))
            }
            _ => self == other,
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => {
                let letters = letters_and_digits(left);
                self.equals(other) || (!letters.is_empty() && letters == letters_and_digits(right))
            }
            _ => self.equals(other),
        }
    }

    pub fn contains(&self, other: &Self) -> anyhow::Result<bool> {
        Ok(match self {
            Self::List(items) => items.iter().any(|item| item.equals(other)),
            _ => comparable(self.text()?).contains(&comparable(other.text()?)),
        })
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(text) => text.trim().is_empty(),
            Self::Number(_) | Self::YesNo(_) => false,
            Self::Time(time) => time.is_none(),
            Self::User(id) => id.is_none(),
            Self::Role(id) => id.is_none(),
            Self::Channel(id) => id.is_none(),
            Self::Playlist(name) => name.is_none(),
            Self::List(items) => items.is_empty(),
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) | Self::Playlist(Some(text)) => f.write_str(text),
            Self::Number(number) => write!(f, "{}", rounded(*number)),
            Self::YesNo(yes) => f.write_str(if *yes { "yes" } else { "no" }),
            Self::Time(Some(time)) => write!(f, "<t:{}:R>", time.timestamp()),
            Self::User(Some(id)) => write!(f, "<@{id}>"),
            Self::Role(Some(id)) => write!(f, "<@&{id}>"),
            Self::Channel(Some(id)) => write!(f, "<#{id}>"),
            Self::Time(None)
            | Self::User(None)
            | Self::Role(None)
            | Self::Channel(None)
            | Self::Playlist(None) => Ok(()),
            Self::List(items) => {
                for (index, item) in items.iter().enumerate() {
                    let separator = if index == 0 { "" } else { ", " };
                    write!(f, "{separator}{item}")?;
                }
                Ok(())
            }
        }
    }
}

pub fn finite(number: f64) -> anyhow::Result<f64> {
    ensure!(number.is_finite(), "the number is infinite");
    Ok(number)
}

/// Three decimals hide the error of binary arithmetic, as in 0.1 + 0.2.
fn rounded(number: f64) -> f64 {
    let rounded = (number * 1000.0).round() / 1000.0;
    if !rounded.is_finite() {
        number
    } else if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

pub fn comparable(text: &str) -> String {
    text.trim().to_lowercase()
}

fn letters_and_digits(text: &str) -> String {
    let mut text = text.to_lowercase();
    text.retain(char::is_alphanumeric);
    text
}

fn standard_emoji(text: &str) -> anyhow::Result<ReactionType> {
    let emoji =
        emojis::get(text.trim()).with_context(|| format!("'{text}' is not a standard emoji"))?;
    Ok(ReactionType::Unicode(emoji.as_str().to_string()))
}

pub fn emoji(text: &str) -> anyhow::Result<ReactionType> {
    if text.trim().starts_with('<') {
        return ReactionType::try_from(text.trim())
            .ok()
            .with_context(|| format!("'{text}' is not an emoji"));
    }
    standard_emoji(text)
}

fn emoji_text(text: &str) -> anyhow::Result<String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    Ok(emoji(text)?.to_string())
}
