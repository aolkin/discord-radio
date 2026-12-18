pub mod bindings;
mod dispatch;
mod hangman;

pub use dispatch::{dispatch, schedule};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::id::{ChannelId, GuildId, MessageId, RoleId, UserId};
use std::collections::HashMap;
use std::fmt::Debug;
use std::time::{Duration, SystemTime};

#[typetag::serde(tag = "type")]
pub trait MessageHandler: Send + Sync + Debug {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response>;
}

#[derive(Debug, Clone)]
pub struct IncomingMessage {
    pub author_id: UserId,
    pub author_roles: Vec<RoleId>,
    pub raw_content: String,
    pub replied_to_bot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub action: Action,
    pub delay: Option<Duration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Message(OutgoingMessage),
    EditMessage(MessageEdit),
    AddReaction(ReactionType),
    RemoveReaction(ReactionType),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutgoingMessage {
    pub content: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub reply: bool,
    pub ephemeral: bool,
    pub chained: Vec<Response>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MessageEdit {
    pub content: String,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAction {
    pub id: u64,
    pub deadline: SystemTime,
    pub channel_id: ChannelId,
    pub target: MessageId,
    pub response: Response,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HandlerBinding {
    pub guild_id: GuildId,
    pub handler: Box<dyn MessageHandler>,
    pub ephemeral_message: Option<MessageId>,
    pub pending: Vec<PendingAction>,
}

pub type ChannelHandlers = HashMap<ChannelId, Vec<HandlerBinding>>;
