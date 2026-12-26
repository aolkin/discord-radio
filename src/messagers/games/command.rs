use super::value::{Type, Value};
use crate::bot_command::BotCommand;
use crate::messagers::{MAX_DELAY_DAYS, delay_from_secs};
use anyhow::{Context as _, ensure};
use serde_json::{Map, Value as Json, json};

/// A field of a bot command, under the name it has in a schedule.
#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct CommandField {
    pub name: &'static str,
    #[cfg_attr(test, serde(rename = "type"))]
    pub ty: Type,
    pub required: bool,
    /// A field and the value of it that makes this one required.
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub required_with: Option<(&'static str, &'static str)>,
    #[cfg_attr(test, serde(skip_serializing_if = "std::ops::Not::not"))]
    pub whole: bool,
    /// Typed text can name game values in braces, as message text does.
    #[cfg_attr(test, serde(skip_serializing_if = "std::ops::Not::not"))]
    pub braces: bool,
}

fn required(name: &'static str, ty: Type) -> CommandField {
    CommandField {
        name,
        ty,
        required: true,
        required_with: None,
        whole: false,
        braces: false,
    }
}

fn with_braces(field: CommandField) -> CommandField {
    CommandField {
        braces: true,
        ..field
    }
}

fn optional(name: &'static str, ty: Type) -> CommandField {
    CommandField {
        required: false,
        ..required(name, ty)
    }
}

/// The fields of the bot command, or `None` when there is no such command.
pub fn command_fields(command: &str) -> Option<Vec<CommandField>> {
    let choice = |options: [&str; 2]| Type::Choice(options.map(str::to_string).to_vec());
    let tier = || required("tier", choice(["manual", "override"]));
    let volume = || optional("volume", Type::Number);
    let duration = || optional("duration", Type::Duration);
    Some(match command {
        "set_config" => vec![required("config", Type::Text)],
        "advance" => vec![optional("playlist", Type::Playlist)],
        "tts_message" => vec![
            with_braces(required("message", Type::Text)),
            volume(),
            CommandField {
                whole: true,
                ..optional("loops", Type::Number)
            },
            optional("encoding", Type::Text),
            optional("playlist", Type::Playlist),
        ],
        "play_track" => vec![
            required("filename", Type::Text),
            volume(),
            optional("start_position", Type::Duration),
            duration(),
        ],
        "force_idle" => vec![optional("signal_preset", Type::Text), duration()],
        "set_signal_preset" => vec![
            tier(),
            optional("preset", Type::Text),
            optional("fade_duration", Type::Duration),
            duration(),
        ],
        "set_channel_status" => vec![
            tier(),
            optional("status", choice(["fixed", "unmanaged"])),
            CommandField {
                required_with: Some(("status", "fixed")),
                ..with_braces(optional("text", Type::Text))
            },
            duration(),
        ],
        "send_message" => vec![
            required("channel_id", Type::Channel),
            with_braces(required("content", Type::Text)),
        ],
        "voice_channel" => vec![optional("channel_id", Type::Channel)],
        _ => return None,
    })
}

impl CommandField {
    /// Adds the field's value to the command's `values`, which hold the fields before it.
    /// An empty optional field is left out.
    pub fn fill(&self, value: Option<Value>, values: &mut Map<String, Json>) -> anyhow::Result<()> {
        let name = self.name;
        let is_required = self.required
            || self
                .required_with
                .is_some_and(|(other, value)| values.get(other).is_some_and(|json| json == value));
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            ensure!(!is_required, "the field '{name}' is empty");
            return Ok(());
        };
        let json = match value {
            Value::Number(number) => self.number(number),
            // Text from a setting or var can be anything, so a choice is checked here.
            _ => self
                .ty
                .to_json(&value)
                .and_then(|json| self.ty.parse(&json).map(|_| json)),
        }
        .with_context(|| format!("field '{name}'"))?;
        values.insert(name.to_string(), json);
        Ok(())
    }

    fn number(&self, number: f64) -> anyhow::Result<Json> {
        ensure!(number >= 0.0, "the number is negative");
        // The DJ adds a duration to the current time, which panics past the clock's range.
        ensure!(
            self.ty != Type::Duration || delay_from_secs(number).is_ok(),
            "the duration is more than {MAX_DELAY_DAYS} days"
        );
        // The commands hold their numbers as f32 and u32.
        ensure!(number <= f64::from(f32::MAX), "the number is too large");
        if !self.whole {
            return Ok(Json::from(number));
        }
        ensure!(number.fract() == 0.0, "the number is not whole");
        ensure!(number <= f64::from(u32::MAX), "the number is too large");
        Ok(Json::from(number as u32))
    }
}

/// Builds the command from its fields' values as a schedule holds it.
pub fn bot_command(command: &str, mut values: Map<String, Json>) -> anyhow::Result<BotCommand> {
    if command == "set_channel_status" {
        let text = values.remove("text");
        if values.get("status").is_some_and(|status| status == "fixed") {
            values.insert("status".to_string(), json!({"fixed": text}));
        }
    }
    let json = if matches!(command, "send_message" | "voice_channel") {
        json!({command: values})
    } else {
        values.insert("type".to_string(), Json::from(command));
        json!({"dj": values})
    };
    serde_json::from_value(json).context("reading the command")
}
