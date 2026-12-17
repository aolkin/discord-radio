use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use serenity::model::id::{ChannelId, MessageId, UserId};
use std::collections::HashMap;
use std::fmt::Debug;
use std::time::Duration;

#[typetag::serde(tag = "type")]
pub trait MessageHandler: Send + Sync + Debug {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response>;
}

#[derive(Debug, Clone)]
pub struct IncomingMessage {
    pub channel_id: ChannelId,
    pub author_id: UserId,
    pub message_id: MessageId,
    pub content: String,
    pub replied_to_bot: bool,
}

#[derive(Debug, Clone)]
pub struct Response {
    pub action: Action,
    pub ephemeral: bool,
    pub delay: Option<Duration>,
}

#[derive(Debug, Clone)]
pub enum Action {
    Message(OutgoingMessage),
    Reaction(ReactionType),
}

#[derive(Debug, Clone, Default)]
pub struct OutgoingMessage {
    pub content: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub reply: bool,
    pub attached: Vec<Response>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EphemeralRef {
    Message(MessageId),
    Reaction {
        message_id: MessageId,
        emoji: ReactionType,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HandlerBinding {
    pub handler: Box<dyn MessageHandler>,
    pub last_ephemeral: Option<EphemeralRef>,
}

pub type ChannelHandlers = HashMap<ChannelId, Vec<HandlerBinding>>;
