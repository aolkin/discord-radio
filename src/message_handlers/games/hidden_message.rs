use crate::message_handlers::{
    Action, IncomingMessage, MessageContents, MessageHandler, OutgoingMessage, Response,
};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use std::collections::BTreeSet;

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenMessage {
    pub message: String,
    pub present: String,
    pub absent: String,
    pub already_guessed: String,
    pub obfuscation: String,
    guessed: BTreeSet<char>,
}

impl Default for HiddenMessage {
    fn default() -> Self {
        Self {
            message: String::new(),
            present: "✅".to_string(),
            absent: "❌".to_string(),
            already_guessed: "🔁".to_string(),
            obfuscation: "⬛".to_string(),
            guessed: BTreeSet::new(),
        }
    }
}

impl HiddenMessage {
    fn board(&self) -> String {
        self.message
            .chars()
            .map(|c| {
                if c.is_ascii_alphabetic() && !self.guessed.contains(&c.to_ascii_lowercase()) {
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
        let (Some(letter), None) = (chars.next(), chars.next()) else {
            return Vec::new();
        };
        if !letter.is_ascii_alphabetic() {
            return Vec::new();
        }
        let letter = letter.to_ascii_lowercase();

        let reaction = if !self.guessed.insert(letter) {
            &self.already_guessed
        } else if self.message.to_ascii_lowercase().contains(letter) {
            &self.present
        } else {
            &self.absent
        };

        let mut responses = vec![
            Response::immediate(Action::AddReaction(ReactionType::Unicode(reaction.clone()))),
            Response::immediate(Action::Message(OutgoingMessage {
                contents: MessageContents {
                    content: self.board(),
                    ..MessageContents::default()
                },
                ephemeral: true,
                ..OutgoingMessage::default()
            })),
        ];
        if self.solved() {
            responses.push(Response::immediate(Action::End));
        }
        responses
    }
}
