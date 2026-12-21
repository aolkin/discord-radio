use crate::audio::dj::manager::AdvanceDjStateRequest;
use crate::bot_command::{BotCommand, DjBotCommand};
use crate::messagers::{
    Action, IncomingMessage, MessageContents, Messager, OutgoingMessage, Response,
};
use anyhow::Context as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use std::collections::BTreeSet;
use std::time::Duration;

const CLOCKS: [&str; 12] = [
    "🕛", "🕐", "🕑", "🕒", "🕓", "🕔", "🕕", "🕖", "🕗", "🕘", "🕙", "🕚",
];

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskMode {
    #[default]
    Letters,
    Alphanumeric,
    NonWhitespace,
}

impl MaskMode {
    fn masks(self, c: char) -> bool {
        match self {
            MaskMode::Letters => c.is_ascii_alphabetic(),
            MaskMode::Alphanumeric => c.is_ascii_alphanumeric(),
            MaskMode::NonWhitespace => !c.is_whitespace(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenMessageConfig {
    pub message: String,
    pub mode: MaskMode,
    pub present: String,
    pub absent: String,
    pub already_guessed: String,
    pub obfuscation: String,
    pub cooldown: f64,
    pub prize: String,
}

impl Default for HiddenMessageConfig {
    fn default() -> Self {
        Self {
            message: String::new(),
            mode: MaskMode::default(),
            present: "✅".to_string(),
            absent: "❌".to_string(),
            already_guessed: "🔁".to_string(),
            obfuscation: "⬛".to_string(),
            cooldown: 0.0,
            prize: String::new(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenMessage {
    config: HiddenMessageConfig,
    last_guess: Option<DateTime<Utc>>,
    guessed: BTreeSet<char>,
}

impl HiddenMessage {
    fn board(&self) -> OutgoingMessage {
        OutgoingMessage {
            contents: MessageContents {
                content: self.obfuscated(),
                ..MessageContents::default()
            },
            ..OutgoingMessage::default()
        }
    }

    fn obfuscated(&self) -> String {
        self.config
            .message
            .chars()
            .map(|c| {
                if self.config.mode.masks(c) && !self.guessed.contains(&c.to_ascii_lowercase()) {
                    self.config.obfuscation.clone()
                } else {
                    c.to_string()
                }
            })
            .collect()
    }
}

#[typetag::serde]
impl Messager for HiddenMessage {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        if self.obfuscated() == self.config.message {
            return Vec::new();
        }
        let mut chars = message.content.trim().chars();
        let (Some(guess), None) = (chars.next(), chars.next()) else {
            return Vec::new();
        };
        if !self.config.mode.masks(guess) {
            return Vec::new();
        }
        let now = Utc::now();
        if let Some(last) = self.last_guess {
            let elapsed = (now - last).as_seconds_f64();
            if elapsed < self.config.cooldown {
                let remaining = self.config.cooldown - elapsed;
                let step = self.config.cooldown / 12.0;
                let parts = ((remaining / step).ceil() as usize).clamp(1, 12);
                let clock = |part: usize| ReactionType::Unicode(CLOCKS[part - 1].to_string());
                let at = |seconds: f64| Duration::from_secs_f64(seconds.max(0.0));
                let mut responses = vec![Response::immediate(Action::AddReaction(clock(parts)))];
                for part in (2..=parts).rev() {
                    let leave = at(remaining - (part - 1) as f64 * step);
                    responses.push(Response {
                        action: Action::AddReaction(clock(part - 1)),
                        delay: leave,
                    });
                    responses.push(Response {
                        action: Action::RemoveReaction(clock(part)),
                        delay: leave,
                    });
                }
                return responses;
            }
        }
        self.last_guess = Some(now);
        let guess = guess.to_ascii_lowercase();

        let reaction = if !self.guessed.insert(guess) {
            &self.config.already_guessed
        } else if self.config.message.to_ascii_lowercase().contains(guess) {
            &self.config.present
        } else {
            &self.config.absent
        };

        let mut responses = vec![
            Response::immediate(Action::AddReaction(ReactionType::Unicode(reaction.clone()))),
            Response::immediate(Action::Message(self.board())),
        ];
        if self.obfuscated() == self.config.message {
            if !self.config.prize.is_empty() {
                responses.push(Response::immediate(Action::Command(BotCommand::Dj(
                    DjBotCommand::Advance(AdvanceDjStateRequest {
                        playlist: Some(self.config.prize.clone()),
                    }),
                ))));
            }
            responses.push(Response::immediate(Action::Activate(false)));
        }
        responses
    }

    fn configure(&mut self, config: serde_json::Value) -> anyhow::Result<Vec<Response>> {
        self.config =
            serde_json::from_value(config).context("parsing the hidden message config")?;
        Ok(Vec::new())
    }

    fn progress(&self) -> serde_json::Value {
        serde_json::json!({
            "board": self.obfuscated(),
            "guessed": self.guessed.iter().collect::<String>(),
            "solved": self.obfuscated() == self.config.message,
            "last_guess": self.last_guess,
        })
    }

    fn activation_messages(&mut self, active: bool) -> Vec<(OutgoingMessage, Duration)> {
        if active {
            vec![(self.board(), Duration::ZERO)]
        } else {
            Vec::new()
        }
    }
}
