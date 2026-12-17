use super::{HandlerBinding, MessageHandler, hangman::Hangman};
use crate::state::Data;
use serenity::model::id::ChannelId;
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
    #[error("{handler} is not bound to channel {channel_id}")]
    NotBound {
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

pub async fn list(data: Data) -> Vec<(ChannelId, &'static str)> {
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
            listed.push((channel_id, binding.handler.typetag_name()));
        }
    }
    listed
}

pub async fn add(data: Data, channel_id: ChannelId, handler: &str) -> Result<(), BindingError> {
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
        handler: new,
        last_ephemeral: None,
    });
    save(data, channel_id, &bindings).await?;
    Ok(())
}

pub async fn remove(data: Data, channel_id: ChannelId, handler: &str) -> Result<(), BindingError> {
    let bindings = channel_bindings(data, channel_id);
    let mut bindings = bindings.lock().await;
    let count = bindings.len();
    bindings.retain(|binding| binding.handler.typetag_name() != handler);
    if bindings.len() == count {
        return Err(BindingError::NotBound {
            channel_id,
            handler: handler.to_string(),
        });
    }
    save(data, channel_id, &bindings).await?;
    Ok(())
}

pub async fn reset(data: Data, channel_id: ChannelId, handler: &str) -> Result<(), BindingError> {
    let new = new_handler(handler)?;
    let bindings = channel_bindings(data, channel_id);
    let mut bindings = bindings.lock().await;
    let binding = bindings
        .iter_mut()
        .find(|binding| binding.handler.typetag_name() == handler)
        .ok_or_else(|| BindingError::NotBound {
            channel_id,
            handler: handler.to_string(),
        })?;
    binding.handler = new;
    save(data, channel_id, &bindings).await?;
    Ok(())
}
