mod buttons;
pub mod dialogues;
mod executor;
pub mod games;
mod runner;

use crate::bot_command::{ActivateMessagerRequest, BotCommand};
pub use buttons::{Button, ButtonPress, submitted_text, text_box};
use dialogues::DialogueDefinition;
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
        active: bool,
    ) -> anyhow::Result<Vec<Response>>;

    fn game_name(&self) -> Option<&str> {
        None
    }

    fn update_game(&mut self, _game: Arc<GameDefinition>) -> anyhow::Result<()> {
        Ok(())
    }

    fn dialogue_name(&self) -> Option<&str> {
        None
    }

    fn update_dialogue(
        &mut self,
        _definition: &DialogueDefinition,
        _active: bool,
    ) -> anyhow::Result<Vec<Response>> {
        Ok(Vec::new())
    }

    fn activated(&mut self, _active: bool) -> Vec<Response> {
        Vec::new()
    }

    fn triggered(&mut self, _trigger: &str) -> Vec<Response> {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Message(OutgoingMessage),
    EditMessage(MessageContents),
    RemoveButtons { interaction_token: String },
    AddReaction(ReactionType),
    RemoveReaction(ReactionType),
    AddRole { role: RoleId, user: UserId },
    RemoveRole { role: RoleId, user: UserId },
    Command(BotCommand),
    Activate(bool),
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message(_) => "message",
            Self::EditMessage(_) => "edit_message",
            Self::RemoveButtons { .. } => "remove_buttons",
            Self::AddReaction(_) => "add_reaction",
            Self::RemoveReaction(_) => "remove_reaction",
            Self::AddRole { .. } => "add_role",
            Self::RemoveRole { .. } => "remove_role",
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

    pub fn activate(&mut self, active: bool) -> Vec<Response> {
        if self.active == active {
            return Vec::new();
        }
        self.active = active;
        let mut responses = self.handler.activated(active);
        if !active {
            responses.retain(|response| {
                !matches!(
                    response.action,
                    Action::Activate(true)
                        | Action::Command(BotCommand::ActivateMessager(ActivateMessagerRequest {
                            active: true,
                            ..
                        }))
                )
            });
        }
        responses
    }

    pub fn get_ready_actions(&mut self) -> VecDeque<(MessageId, Action)> {
        let now = SystemTime::now();
        self.pending.sort_by_key(|pending| pending.deadline);
        self.pending
            .extract_if(.., |pending| pending.deadline <= now)
            .map(|pending| (pending.target, pending.action))
            .collect()
    }

    pub fn extract_ready(
        &mut self,
        target: Option<MessageId>,
        responses: Vec<Response>,
    ) -> VecDeque<(MessageId, Action)> {
        let target = target.unwrap_or(MessageId::new(1));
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

    pub fn update_dialogue(&mut self, definition: &DialogueDefinition) -> anyhow::Result<()> {
        let responses = self.handler.update_dialogue(definition, self.active)?;
        let now = SystemTime::now();
        self.pending
            .extend(responses.into_iter().map(|response| PendingAction {
                deadline: now + response.delay,
                target: MessageId::new(1),
                action: response.action,
            }));
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MessagerSelection {
    #[serde(skip)]
    pub guild_id: Option<GuildId>,
    pub channel_id: Option<ChannelId>,
    pub name: Option<String>,
}

impl MessagerSelection {
    pub fn channel(channel_id: ChannelId) -> Self {
        Self {
            channel_id: Some(channel_id),
            ..Self::default()
        }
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
