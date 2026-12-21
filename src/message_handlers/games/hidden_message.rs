use crate::message_handlers::{
    Action, IncomingMessage, MessageContents, MessageHandler, OutgoingMessage, Response,
};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use std::collections::BTreeSet;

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

    fn solved(&self) -> bool {
        self.message
            .chars()
            .filter(char::is_ascii_alphabetic)
            .all(|c| self.guessed.contains(&c.to_ascii_lowercase()))
    }
}

#[typetag::serde]
impl MessageHandler for HiddenMessage {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        let mut chars = message.raw_content.trim().chars();
        let (Some(guess), None) = (chars.next(), chars.next()) else {
            return Vec::new();
        };
        if !self.mode.masks(guess) {
            return Vec::new();
        }
        let guess = guess.to_ascii_lowercase();

        let reaction = if !self.guessed.insert(guess) {
            &self.already_guessed
        } else if self.message.to_ascii_lowercase().contains(guess) {
            &self.present
        } else {
            &self.absent
        };

        let mut responses = vec![
            Response::immediate(Action::AddReaction(ReactionType::Unicode(reaction.clone()))),
            Response::immediate(Action::Message(OutgoingMessage {
                contents: MessageContents {
                    content: self.obfuscated(),
                    ..MessageContents::default()
                },
                ephemeral: self.ephemeral,
                ..OutgoingMessage::default()
            })),
        ];
        if self.solved() {
            responses.push(Response::immediate(Action::End));
        }
        responses
    }
}
