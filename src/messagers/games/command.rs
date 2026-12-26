use super::value::{Type, Value, finite};
use crate::bot_command::BotCommand;
use crate::messagers::{MAX_DELAY_DAYS, delay_from_secs};
use anyhow::{Context as _, bail, ensure};
use serde_json::{Map, Value as Json, json};

#[derive(Debug)]
pub struct CommandField {
    pub name: &'static str,
    pub ty: Type,
    pub required: bool,
    pub required_with: Option<(&'static str, &'static str)>,
    pub braces: bool,
}

fn required(name: &'static str, ty: Type) -> CommandField {
    CommandField {
        name,
        ty,
        required: true,
        required_with: None,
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
            optional("loops", Type::Number),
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
        "trigger_messager" => vec![
            optional("channel_id", Type::Channel),
            optional("name", Type::Text),
            required("trigger", Type::Text),
        ],
        "activate_messager" => vec![
            required("channel_id", Type::Channel),
            required("name", Type::Text),
            required("active", Type::YesNo),
        ],
        _ => return None,
    })
}

/// The fields of the bot command. Fails when one of the given names is not a field.
pub fn known_fields<'a>(
    command: &str,
    mut given: impl Iterator<Item = &'a str>,
) -> anyhow::Result<Vec<CommandField>> {
    let fields = command_fields(command).context("there is no such command")?;
    if let Some(name) = given.find(|name| fields.iter().all(|field| field.name != *name)) {
        bail!("there is no field '{name}'");
    }
    Ok(fields)
}

impl CommandField {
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
            _ => self.ty.to_json(&value),
        }
        .with_context(|| format!("field '{name}'"))?;
        values.insert(name.to_string(), json);
        Ok(())
    }

    fn number(&self, number: f64) -> anyhow::Result<Json> {
        if self.ty == Type::Duration {
            delay_from_secs(number)?;
        }
        let number = finite(number)?;
        Ok(if number.fract() == 0.0 {
            Json::from(number as i64)
        } else {
            Json::from(number)
        })
    }
}

pub fn bot_command(command: &str, mut values: Map<String, Json>) -> anyhow::Result<BotCommand> {
    if command == "set_channel_status" {
        let text = values.remove("text");
        if values.get("status").is_some_and(|status| status == "fixed") {
            values.insert("status".to_string(), json!({"fixed": text}));
        }
    }
    let json = if matches!(
        command,
        "send_message" | "voice_channel" | "trigger_messager" | "activate_messager"
    ) {
        json!({command: values})
    } else {
        values.insert("type".to_string(), Json::from(command));
        json!({"dj": values})
    };
    serde_json::from_value(json).context("reading the command")
}
