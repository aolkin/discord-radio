mod buttons;
mod countdown;
pub mod dialogues;
mod executor;
pub mod games;
mod runner;

use crate::bot_command::BotCommand;
use anyhow::ensure;
pub use buttons::{Button, ButtonPress, submitted_text, text_box};
pub use countdown::countdown;
use games::GameDefinition;
pub use runner::{MessagerCommand, MessagerHandle, MessagerRunner, MessagerStatus};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::guild::Guild;
use serenity::model::id::{ChannelId, GuildId, MessageId, RoleId, UserId};
use std::collections::VecDeque;
use std::fmt::Debug;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[typetag::serde(tag = "type")]
pub trait Messager: Send + Sync + Debug {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response>;

    fn configure(
        &mut self,
        config: serde_json::Value,
        guild: &Guild,
    ) -> anyhow::Result<Vec<Response>>;

    fn game_name(&self) -> Option<&str> {
        None
    }

    fn update_game(&mut self, _game: Arc<GameDefinition>) -> anyhow::Result<()> {
        Ok(())
    }

    fn activated(&mut self, _active: bool) -> Vec<Response> {
        Vec::new()
    }

    fn timer_finished(&mut self, _timer: &str) -> Vec<Response> {
        Vec::new()
    }

    fn button_pressed(&mut self, _press: &ButtonPress) -> Vec<Response> {
        Vec::new()
    }
}

#[derive(Debug, Clone)]
pub struct IncomingMessage {
    pub message_id: MessageId,
    pub author_id: UserId,
    pub author_roles: Vec<RoleId>,
    pub raw_content: String,
    pub content: String,
    pub mentions: Vec<Mention>,
    pub replied_to: RepliedTo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RepliedTo {
    None,
    Bot,
    User(UserId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub action: Action,
    #[serde(default)]
    pub delay: Duration,
}

impl Response {
    pub fn immediate(action: Action) -> Self {
        Self {
            action,
            delay: Duration::ZERO,
        }
    }
}

/// The target of responses that have no message in the channel to act on.
const NO_MESSAGE: MessageId = MessageId::new(1);

const MAX_DELAY_DAYS: u64 = 365;

const MIN_PAUSE: Duration = Duration::from_secs(1);

pub fn delay_from_secs(seconds: f64) -> anyhow::Result<Duration> {
    let max = Duration::from_secs(MAX_DELAY_DAYS * 24 * 60 * 60);
    ensure!(
        seconds <= max.as_secs_f64(),
        "the wait is more than {MAX_DELAY_DAYS} days"
    );
    Ok(Duration::from_secs_f64(seconds.max(0.0)))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Message(OutgoingMessage),
    EditMessage(MessageContents),
    RemoveButtons { interaction_token: String },
    AddReaction(ReactionType),
    RemoveReaction(ReactionType),
    GiveRole { role: RoleId, user: UserId },
    RemoveRole { role: RoleId, user: UserId },
    Command(BotCommand),
    Activate(bool),
    StartTimer { timer: String, length: Duration },
    CancelTimer(String),
    TimerFinished(String),
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message(_) => "message",
            Self::EditMessage(_) => "edit_message",
            Self::RemoveButtons { .. } => "remove_buttons",
            Self::AddReaction(_) => "add_reaction",
            Self::RemoveReaction(_) => "remove_reaction",
            Self::GiveRole { .. } => "give_role",
            Self::RemoveRole { .. } => "remove_role",
            Self::Activate(_) => "activate",
            Self::StartTimer { .. } => "start_timer",
            Self::CancelTimer(_) => "cancel_timer",
            Self::TimerFinished(_) => "timer_finished",
            Self::Command(command) => command.name(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageContents {
    pub content: String,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OutgoingMessage {
    pub contents: MessageContents,
    pub reply: bool,
    pub ephemeral: bool,
    pub to: Destination,
    pub buttons: Vec<Button>,
    pub chained: Vec<Response>,
    /// Run instead of `chained` when the message cannot be sent.
    pub on_failure: Vec<Response>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub enum Destination {
    #[default]
    Channel,
    /// Only the user who caused the interaction sees the message.
    Private {
        interaction_token: String,
    },
    DirectMessages(UserId),
}

impl OutgoingMessage {
    pub fn text(content: String) -> Self {
        Self {
            contents: MessageContents {
                content,
                ..MessageContents::default()
            },
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAction {
    pub deadline: SystemTime,
    pub target: MessageId,
    pub action: Action,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MessagerBinding {
    pub channel_id: ChannelId,
    pub name: String,
    pub guild_id: GuildId,
    pub handler: Box<dyn Messager>,
    #[serde(default = "default_active")]
    pub active: bool,
    pub ephemeral_message: Option<MessageId>,
    pub pending: Vec<PendingAction>,
}

impl MessagerBinding {
    pub fn new(
        guild_id: GuildId,
        channel_id: ChannelId,
        name: String,
        handler: Box<dyn Messager>,
    ) -> Self {
        Self {
            channel_id,
            name,
            guild_id,
            handler,
            active: false,
            ephemeral_message: None,
            pending: Vec::new(),
        }
    }

    pub fn activate(&mut self, active: bool) -> VecDeque<(MessageId, Action)> {
        if self.active == active {
            return VecDeque::new();
        }
        self.active = active;
        let mut responses = self.handler.activated(active);
        for response in &mut responses {
            if matches!(response.action, Action::Command(BotCommand::TurnGame(_))) {
                response.delay = response.delay.max(MIN_PAUSE);
            }
        }
        self.extract_ready(MessageId::new(1), responses)
    }

    pub fn update_game(&mut self, game: Arc<GameDefinition>) -> anyhow::Result<()> {
        self.handler.update_game(Arc::clone(&game))?;
        self.pending.retain(|pending| match &pending.action {
            Action::TimerFinished(timer) => game.triggers.iter().any(|t| t.is_for_timer(timer)),
            _ => true,
        });
        Ok(())
    }

    pub fn start_timer(&mut self, timer: String, length: Duration) {
        self.cancel_timer(&timer);
        self.pending.push(PendingAction {
            deadline: SystemTime::now() + length.max(MIN_PAUSE),
            target: MessageId::new(1),
            action: Action::TimerFinished(timer),
        });
    }

    pub fn cancel_timer(&mut self, timer: &str) {
        self.pending.retain(
            |pending| !matches!(&pending.action, Action::TimerFinished(name) if name == timer),
        );
    }

    pub fn finish_timer(
        &mut self,
        target: MessageId,
        timer: &str,
    ) -> VecDeque<(MessageId, Action)> {
        if !self.active {
            return VecDeque::new();
        }
        let responses = self.handler.timer_finished(timer);
        self.extract_ready(target, responses)
    }

    pub fn get_ready_actions(&mut self) -> VecDeque<(MessageId, Action)> {
        let now = SystemTime::now();
        self.pending.sort_by_key(|pending| pending.deadline);
        let due = self
            .pending
            .partition_point(|pending| pending.deadline <= now);
        let ready = self.pending[..due]
            .iter()
            .position(|pending| matches!(pending.action, Action::TimerFinished(_)))
            .map_or(due, |timer| timer + 1);
        self.pending
            .drain(..ready)
            .map(|pending| (pending.target, pending.action))
            .collect()
    }

    pub fn extract_ready(
        &mut self,
        target: MessageId,
        responses: Vec<Response>,
    ) -> VecDeque<(MessageId, Action)> {
        let mut ready = VecDeque::new();
        for response in responses {
            if response.delay.is_zero() {
                ready.push_back((target, response.action));
            } else {
                self.pending.push(PendingAction {
                    deadline: SystemTime::now() + response.delay,
                    target,
                    action: response.action,
                });
            }
        }
        ready
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mention {
    User(UserId),
    Role(RoleId),
    Channel(ChannelId),
}

pub fn default_active() -> bool {
    true
}
