use super::{EphemeralRecord, HandlerBinding, MessageHandler, hangman::Hangman};
use crate::state::Data;
use serenity::model::id::{ChannelId, GuildId};
use std::sync::Arc;
use tokio::sync::Mutex;

pub const HANDLER_TYPES: &[&str] = &["Hangman"];

#[derive(Debug, thiserror::Error)]
pub enum BindingError {
    #[error("unknown message handler type {0}")]
    UnknownHandler(String),
    #[error("{handler} is already bound to channel {channel_id}")]
    AlreadyBound {
        channel_id: ChannelId,
        handler: String,
    },
    #[error("{handler} is not bound to channel {channel_id} in guild {guild_id}")]
    NotBound {
        guild_id: GuildId,
        channel_id: ChannelId,
        handler: String,
    },
    #[error(transparent)]
    Save(#[from] anyhow::Error),
}

fn new_handler(handler: &str) -> Result<Box<dyn MessageHandler>, BindingError> {
    match handler {
        "Hangman" => Ok(Box::new(Hangman::default())),
        _ => Err(BindingError::UnknownHandler(handler.to_string())),
    }
}

fn channel_bindings(data: Data, channel_id: ChannelId) -> Arc<Mutex<Vec<HandlerBinding>>> {
    data.message_handlers
        .lock()
        .unwrap()
        .entry(channel_id)
        .or_default()
        .clone()
}

fn matches(binding: &HandlerBinding, guild_id: GuildId, handler: &str) -> bool {
    binding.guild_id == guild_id && binding.handler.typetag_name() == handler
}

pub async fn save(
    data: Data,
    channel_id: ChannelId,
    bindings: &[HandlerBinding],
) -> anyhow::Result<()> {
    if bindings.is_empty() {
        data.state_store.remove_message_handlers(channel_id).await
    } else {
        data.state_store
            .save_message_handlers(channel_id, bindings)
            .await
    }
}

pub async fn list(data: Data, guild_id: GuildId) -> Vec<(ChannelId, &'static str)> {
    let channels: Vec<_> = data
        .message_handlers
        .lock()
        .unwrap()
        .iter()
        .map(|(channel_id, bindings)| (*channel_id, bindings.clone()))
        .collect();
    let mut listed = Vec::new();
    for (channel_id, bindings) in channels {
        for binding in bindings.lock().await.iter() {
            if binding.guild_id == guild_id {
                listed.push((channel_id, binding.handler.typetag_name()));
            }
        }
    }
    listed
}

pub async fn add(
    data: Data,
    guild_id: GuildId,
    channel_id: ChannelId,
    handler: &str,
) -> Result<(), BindingError> {
    let new = new_handler(handler)?;
    let bindings = channel_bindings(data, channel_id);
    let mut bindings = bindings.lock().await;
    if bindings
        .iter()
        .any(|binding| binding.handler.typetag_name() == handler)
    {
        return Err(BindingError::AlreadyBound {
            channel_id,
            handler: handler.to_string(),
        });
    }
    bindings.push(HandlerBinding {
        guild_id,
        handler: new,
        ephemeral: EphemeralRecord::default(),
    });
    save(data, channel_id, &bindings).await?;
    Ok(())
}

pub async fn remove(
    data: Data,
    guild_id: GuildId,
    channel_id: ChannelId,
    handler: &str,
) -> Result<(), BindingError> {
    let bindings = channel_bindings(data, channel_id);
    let mut bindings = bindings.lock().await;
    let count = bindings.len();
    bindings.retain(|binding| !matches(binding, guild_id, handler));
    if bindings.len() == count {
        return Err(BindingError::NotBound {
            guild_id,
            channel_id,
            handler: handler.to_string(),
        });
    }
    save(data, channel_id, &bindings).await?;
    Ok(())
}

pub async fn reset(
    data: Data,
    guild_id: GuildId,
    channel_id: ChannelId,
    handler: &str,
) -> Result<(), BindingError> {
    let new = new_handler(handler)?;
    let bindings = channel_bindings(data, channel_id);
    let mut bindings = bindings.lock().await;
    let binding = bindings
        .iter_mut()
        .find(|binding| matches(binding, guild_id, handler))
        .ok_or_else(|| BindingError::NotBound {
            guild_id,
            channel_id,
            handler: handler.to_string(),
        })?;
    binding.handler = new;
    save(data, channel_id, &bindings).await?;
    Ok(())
}
