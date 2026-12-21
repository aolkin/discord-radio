mod executor;
mod games;
mod runner;

use crate::bot_command::BotCommand;
pub use runner::{MessagerCommand, MessagerHandle, MessagerRunner, MessagerStatus};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::id::{ChannelId, GuildId, MessageId, RoleId, UserId};
use std::collections::VecDeque;
use std::fmt::Debug;
use std::time::{Duration, SystemTime};

#[typetag::serde(tag = "type")]
pub trait Messager: Send + Sync + Debug {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response>;

    fn configure(&mut self, config: serde_json::Value) -> anyhow::Result<Vec<Response>>;

    fn progress(&self) -> serde_json::Value {
        serde_json::Value::Null
    }

    fn activation_messages(&mut self, _active: bool) -> Vec<(OutgoingMessage, Duration)> {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Message(OutgoingMessage),
    EditMessage(MessageContents),
    AddReaction(ReactionType),
    RemoveReaction(ReactionType),
    Command(BotCommand),
    Activate(bool),
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message(_) => "message",
            Self::EditMessage(_) => "edit_message",
            Self::AddReaction(_) => "add_reaction",
            Self::RemoveReaction(_) => "remove_reaction",
            Self::Activate(_) => "activate",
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
    pub chained: Vec<Response>,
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
        let responses = self
            .handler
            .activation_messages(active)
            .into_iter()
            .map(|(message, delay)| Response {
                action: Action::Message(message),
                delay,
            })
            .collect();
        self.extract_ready(MessageId::new(1), responses)
    }

    pub fn get_ready_actions(&mut self) -> VecDeque<(MessageId, Action)> {
        let now = SystemTime::now();
        self.pending
            .extract_if(.., |pending| pending.deadline <= now)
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
