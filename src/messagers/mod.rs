mod executor;
mod games;
mod runner;

use crate::bot_command::BotCommand;
use games::hidden_message::{HiddenMessage, HiddenMessageState};
pub use runner::{MessagerCommand, MessagerHandle, MessagerRunner, MessagerStatus};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::id::{ChannelId, GuildId, MessageId, RoleId, UserId};
use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

pub trait Messager: Sized {
    type State;

    fn handle(&self, state: &mut Self::State, message: &IncomingMessage) -> Vec<Response>;

    fn configure(&mut self, config: Self, state: &mut Self::State);

    fn activation_messages(
        &self,
        _state: &mut Self::State,
        _active: bool,
    ) -> Vec<(OutgoingMessage, Duration)> {
        Vec::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum MessagerConfig {
    HiddenMessage(HiddenMessage),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum MessagerState {
    HiddenMessage(HiddenMessageState),
}

impl MessagerConfig {
    pub fn type_name(&self) -> &'static str {
        match self {
            MessagerConfig::HiddenMessage(_) => "HiddenMessage",
        }
    }

    fn initial_state(&self) -> MessagerState {
        match self {
            MessagerConfig::HiddenMessage(_) => {
                MessagerState::HiddenMessage(HiddenMessageState::default())
            }
        }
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
    pub config: MessagerConfig,
    pub state: MessagerState,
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
        config: MessagerConfig,
    ) -> Self {
        Self {
            channel_id,
            name,
            guild_id,
            state: config.initial_state(),
            config,
            active: false,
            ephemeral_message: None,
            pending: Vec::new(),
        }
    }

    pub fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        match (&self.config, &mut self.state) {
            (MessagerConfig::HiddenMessage(config), MessagerState::HiddenMessage(state)) => {
                config.handle(state, message)
            }
        }
    }

    pub fn configure(&mut self, config: MessagerConfig) {
        match (&mut self.config, &mut self.state, config) {
            (
                MessagerConfig::HiddenMessage(current),
                MessagerState::HiddenMessage(state),
                MessagerConfig::HiddenMessage(config),
            ) => current.configure(config, state),
        }
    }

    fn activation_messages(&mut self, active: bool) -> Vec<(OutgoingMessage, Duration)> {
        match (&self.config, &mut self.state) {
            (MessagerConfig::HiddenMessage(config), MessagerState::HiddenMessage(state)) => {
                config.activation_messages(state, active)
            }
        }
    }

    pub fn activate(&mut self, active: bool) -> VecDeque<(MessageId, Action)> {
        self.active = active;
        let responses = self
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
