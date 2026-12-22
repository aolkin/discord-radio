use crate::audio::dj::manager::AdvanceDjStateRequest;
use crate::bot_command::{BotCommand, DjBotCommand};
use crate::messagers::{
    Action, IncomingMessage, MessageContents, Messager, OutgoingMessage, Response,
};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenMessage {
    pub message: String,
    pub mode: MaskMode,
    pub present: String,
    pub absent: String,
    pub already_guessed: String,
    pub obfuscation: String,
    pub cooldown: f64,
    pub prize: String,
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
            cooldown: 0.0,
            prize: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenMessageState {
    last_guess: Option<DateTime<Utc>>,
    guessed: BTreeSet<char>,
}

impl HiddenMessage {
    fn board(&self, state: &HiddenMessageState) -> OutgoingMessage {
        OutgoingMessage {
            contents: MessageContents {
                content: self.obfuscated(state),
                ..MessageContents::default()
            },
            ..OutgoingMessage::default()
        }
    }

    fn obfuscated(&self, state: &HiddenMessageState) -> String {
        self.message
            .chars()
            .map(|c| {
                if self.mode.masks(c) && !state.guessed.contains(&c.to_ascii_lowercase()) {
                    self.obfuscation.clone()
                } else {
                    c.to_string()
                }
            })
            .collect()
    }
}

impl Messager for HiddenMessage {
    type State = HiddenMessageState;

    fn configure(&mut self, config: Self, _state: &mut HiddenMessageState) {
        *self = config;
    }

    fn handle(&self, state: &mut HiddenMessageState, message: &IncomingMessage) -> Vec<Response> {
        if self.obfuscated(state) == self.message {
            return Vec::new();
        }
        let mut chars = message.content.trim().chars();
        let (Some(guess), None) = (chars.next(), chars.next()) else {
            return Vec::new();
        };
        if !self.mode.masks(guess) {
            return Vec::new();
        }
        let now = Utc::now();
        if let Some(last) = state.last_guess {
            let elapsed = (now - last).as_seconds_f64();
            if elapsed < self.cooldown {
                let remaining = self.cooldown - elapsed;
                let step = self.cooldown / 12.0;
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
        state.last_guess = Some(now);
        let guess = guess.to_ascii_lowercase();

        let reaction = if !state.guessed.insert(guess) {
            &self.already_guessed
        } else if self.message.to_ascii_lowercase().contains(guess) {
            &self.present
        } else {
            &self.absent
        };

        let mut responses = vec![
            Response::immediate(Action::AddReaction(ReactionType::Unicode(reaction.clone()))),
            Response::immediate(Action::Message(self.board(state))),
        ];
        if self.obfuscated(state) == self.message {
            if !self.prize.is_empty() {
                responses.push(Response::immediate(Action::Command(BotCommand::Dj(
                    DjBotCommand::Advance(AdvanceDjStateRequest {
                        playlist: Some(self.prize.clone()),
                    }),
                ))));
            }
            responses.push(Response::immediate(Action::Activate(false)));
        }
        responses
    }

    fn activation_messages(
        &self,
        state: &mut HiddenMessageState,
        active: bool,
    ) -> Vec<(OutgoingMessage, Duration)> {
        if active {
            vec![(self.board(state), Duration::ZERO)]
        } else {
            Vec::new()
        }
    }
}
