use crate::messagers::{
    Action, IncomingMessage, MessageContents, Messager, OutgoingMessage, Response,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::id::UserId;
use std::collections::{BTreeMap, BTreeSet};

const CLOCKS: [&str; 12] = [
    "🕐", "🕑", "🕒", "🕓", "🕔", "🕕", "🕖", "🕗", "🕘", "🕙", "🕚", "🕛",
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
pub struct HiddenMessage {
    pub message: String,
    pub mode: MaskMode,
    pub present: String,
    pub absent: String,
    pub already_guessed: String,
    pub obfuscation: String,
    pub ephemeral: bool,
    pub cooldown: f64,
    last_guess: BTreeMap<UserId, DateTime<Utc>>,
    guessed: BTreeSet<char>,
}

impl Default for HiddenMessage {
    fn default() -> Self {
        Self {
            message: String::new(),
            mode: MaskMode::default(),
            present: "✅".to_string(),
            absent: "❌".to_string(),
            already_guessed: "🔁".to_string(),
            obfuscation: "⬛".to_string(),
            ephemeral: true,
            cooldown: 0.0,
            last_guess: BTreeMap::new(),
            guessed: BTreeSet::new(),
        }
    }
}

impl HiddenMessage {
    fn obfuscated(&self) -> String {
        self.message
            .chars()
            .map(|c| {
                if self.mode.masks(c) && !self.guessed.contains(&c.to_ascii_lowercase()) {
                    self.obfuscation.clone()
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
        if self.obfuscated() == self.message {
            return Vec::new();
        }
        let mut chars = message.raw_content.trim().chars();
        let (Some(guess), None) = (chars.next(), chars.next()) else {
            return Vec::new();
        };
        if !self.mode.masks(guess) {
            return Vec::new();
        }
        let now = Utc::now();
        if let Some(last) = self.last_guess.get(&message.author_id) {
            let elapsed = (now - *last).as_seconds_f64();
            if elapsed < self.cooldown {
                let parts = (12.0 * (self.cooldown - elapsed) / self.cooldown).ceil() as usize;
                return vec![Response::immediate(Action::AddReaction(
                    ReactionType::Unicode(CLOCKS[parts.clamp(1, 12) - 1].to_string()),
                ))];
            }
        }
        self.last_guess.insert(message.author_id, now);
        let guess = guess.to_ascii_lowercase();

        let reaction = if !self.guessed.insert(guess) {
            &self.already_guessed
        } else if self.message.to_ascii_lowercase().contains(guess) {
            &self.present
        } else {
            &self.absent
        };

        vec![
            Response::immediate(Action::AddReaction(ReactionType::Unicode(reaction.clone()))),
            Response::immediate(Action::Message(OutgoingMessage {
                contents: MessageContents {
                    content: self.obfuscated(),
                    ..MessageContents::default()
                },
                ephemeral: self.ephemeral,
                ..OutgoingMessage::default()
            })),
        ]
    }
}
