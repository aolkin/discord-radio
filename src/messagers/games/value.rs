use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use serenity::model::channel::ReactionType;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

/// The stored values of settings or vars by name, each in the JSON form of its declared type.
pub type StoredValues = BTreeMap<String, Json>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    Text,
    Number,
    Duration,
    YesNo,
}

impl Type {
    pub fn is_number(&self) -> bool {
        matches!(self, Self::Number | Self::Duration)
    }

    pub fn accepts(&self, other: &Self) -> bool {
        self == other || (self.is_number() && other.is_number())
    }

    pub fn blank(&self) -> Value {
        match self {
            Self::Text => Value::Text(String::new()),
            Self::Number | Self::Duration => Value::Number(0.0),
            Self::YesNo => Value::YesNo(false),
        }
    }

    pub fn parse(&self, json: &Json) -> anyhow::Result<Value> {
        let value = Value::typed(json)?;
        if !self.accepts(&value.type_of()) {
            bail!("{json} is {}, not {self}", value.type_of());
        }
        Ok(value)
    }
}

impl Display for Type {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text => "text",
            Self::Number => "a number",
            Self::Duration => "a duration",
            Self::YesNo => "a yes/no value",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    YesNo(bool),
}

impl Value {
    /// Reads a value typed into a rule, whose type is that of its JSON form.
    pub fn typed(json: &Json) -> anyhow::Result<Self> {
        match json {
            Json::String(text) => Ok(Self::Text(text.clone())),
            Json::Number(number) => Ok(Self::Number(
                number.as_f64().context("the number is too large")?,
            )),
            Json::Bool(yes) => Ok(Self::YesNo(*yes)),
            Json::Null | Json::Array(_) | Json::Object(_) => {
                bail!("{json} is not text, a number or a yes/no value")
            }
        }
    }

    pub fn type_of(&self) -> Type {
        match self {
            Self::Text(_) => Type::Text,
            Self::Number(_) => Type::Number,
            Self::YesNo(_) => Type::YesNo,
        }
    }

    pub fn to_json(&self) -> anyhow::Result<Json> {
        match self {
            Self::Text(text) => Ok(Json::from(text.as_str())),
            Self::Number(number) if number.is_finite() => Ok(Json::from(*number)),
            Self::Number(_) => bail!("the number is too large"),
            Self::YesNo(yes) => Ok(Json::from(*yes)),
        }
    }

    pub fn number(&self) -> anyhow::Result<f64> {
        match self {
            Self::Number(number) => Ok(*number),
            _ => bail!("'{self}' is {}, not a number", self.type_of()),
        }
    }

    pub fn text(&self) -> anyhow::Result<&str> {
        match self {
            Self::Text(text) => Ok(text),
            _ => bail!("'{self}' is {}, not text", self.type_of()),
        }
    }

    pub fn yes_no(&self) -> anyhow::Result<bool> {
        match self {
            Self::YesNo(yes) => Ok(*yes),
            _ => bail!("'{self}' is {}, not a yes/no value", self.type_of()),
        }
    }

    pub fn equals(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => comparable(left) == comparable(right),
            _ => self == other,
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Number(number) => write!(f, "{number}"),
            Self::YesNo(yes) => f.write_str(if *yes { "yes" } else { "no" }),
        }
    }
}

pub fn comparable(text: &str) -> String {
    text.trim().to_lowercase()
}

pub fn standard_emoji(text: &str) -> anyhow::Result<ReactionType> {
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
