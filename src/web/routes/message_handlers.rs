use crate::handlers::discord::get_channel_name;
use crate::message_handlers::bindings::{self, BindingError, HANDLER_TYPES};
use crate::state::Data;
use crate::web::error::ApiError;
use crate::web::routes::discord::{ready_cache, sendable_channels, unknown_guild};
use axum::Json as AxumJson;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serenity::model::channel::Channel;
use serenity::model::id::{ChannelId, GuildId};

#[derive(Debug, Serialize)]
pub struct ChannelTarget {
    pub channel_id: String,
    pub name: Option<String>,
    pub thread_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BindingResponse {
    #[serde(flatten)]
    pub channel: ChannelTarget,
    pub handler: &'static str,
}

#[derive(Debug, Serialize)]
pub struct MessageHandlersResponse {
    pub bindings: Vec<BindingResponse>,
    pub channels: Vec<ChannelTarget>,
    pub handlers: &'static [&'static str],
}

#[derive(Debug, Deserialize)]
pub struct BindRequest {
    pub channel_id: ChannelId,
    pub handler: String,
}

type ChannelNames = (Option<String>, Option<String>);

fn cached_channel_name(
    bot_state: &Data,
    guild_id: GuildId,
    channel_id: ChannelId,
) -> Result<Option<ChannelNames>, ApiError> {
    let guild = ready_cache(bot_state)?
        .guild(guild_id)
        .ok_or_else(|| unknown_guild(guild_id))?;
    let in_guild = guild.channels.contains_key(&channel_id)
        || guild.threads.iter().any(|thread| thread.id == channel_id);
    Ok(in_guild.then(|| get_channel_name(&guild, channel_id)))
}

fn cached_parent_name(
    bot_state: &Data,
    guild_id: GuildId,
    parent_id: Option<ChannelId>,
) -> Option<String> {
    let guild = bot_state.cache.get()?.guild(guild_id)?;
    guild
        .channels
        .get(&parent_id?)
        .map(|parent| parent.name.clone())
}

async fn fetched_channel_name(
    bot_state: &Data,
    guild_id: GuildId,
    channel_id: ChannelId,
) -> ChannelNames {
    match crate::web::http().get_channel(channel_id).await {
        Ok(Channel::Guild(channel)) if channel.guild_id == guild_id => {
            if channel.thread_metadata.is_some() {
                (
                    cached_parent_name(bot_state, guild_id, channel.parent_id),
                    Some(channel.name),
                )
            } else {
                (Some(channel.name), None)
            }
        }
        Ok(_) => (None, None),
        Err(e) => {
            tracing::warn!("Failed to fetch channel {channel_id}: {e:#}");
            (None, None)
        }
    }
}

async fn channel_target(
    bot_state: &Data,
    guild_id: GuildId,
    channel_id: ChannelId,
) -> Result<ChannelTarget, ApiError> {
    let (name, thread_name) = match cached_channel_name(bot_state, guild_id, channel_id)? {
        Some(names) => names,
        None => fetched_channel_name(bot_state, guild_id, channel_id).await,
    };
    Ok(ChannelTarget {
        channel_id: channel_id.to_string(),
        name,
        thread_name,
    })
}

fn sendable_targets(bot_state: Data, guild_id: GuildId) -> Result<Vec<ChannelTarget>, ApiError> {
    let channels = sendable_channels(bot_state, guild_id)?;
    let guild = ready_cache(&bot_state)?
        .guild(guild_id)
        .ok_or_else(|| unknown_guild(guild_id))?;
    let mut targets = Vec::new();
    for (channel_id, name) in channels {
        targets.push(ChannelTarget {
            channel_id: channel_id.to_string(),
            name: Some(name.clone()),
            thread_name: None,
        });
        let mut threads: Vec<_> = guild
            .threads
            .iter()
            .filter(|thread| thread.parent_id == Some(channel_id))
            .collect();
        threads.sort_by_key(|thread| thread.id);
        targets.extend(threads.into_iter().map(|thread| ChannelTarget {
            channel_id: thread.id.to_string(),
            name: Some(name.clone()),
            thread_name: Some(thread.name.clone()),
        }));
    }
    Ok(targets)
}

fn binding_error(error: BindingError) -> ApiError {
    let status = match error {
        BindingError::UnknownHandler(_) => StatusCode::BAD_REQUEST,
        BindingError::AlreadyBound { .. } => StatusCode::CONFLICT,
        BindingError::NotBound { .. } => StatusCode::NOT_FOUND,
        BindingError::Save(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ApiError::new(status, error)
}

pub async fn get_message_handlers(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<MessageHandlersResponse>, ApiError> {
    let mut listed = Vec::new();
    for (channel_id, handler) in bindings::list(bot_state, guild_id).await {
        let channel = channel_target(&bot_state, guild_id, channel_id).await?;
        listed.push(BindingResponse { channel, handler });
    }
    listed.sort_by(|a, b| {
        (&a.channel.name, &a.channel.thread_name, a.handler).cmp(&(
            &b.channel.name,
            &b.channel.thread_name,
            b.handler,
        ))
    });

    Ok(AxumJson(MessageHandlersResponse {
        bindings: listed,
        channels: sendable_targets(bot_state, guild_id)?,
        handlers: HANDLER_TYPES,
    }))
}

pub async fn bind_message_handler(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindRequest>,
) -> Result<StatusCode, ApiError> {
    let sendable = sendable_targets(bot_state, guild_id)?
        .iter()
        .any(|target| target.channel_id == request.channel_id.to_string());
    if !sendable {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            anyhow::anyhow!(
                "The bot cannot send messages to channel {} in guild {guild_id}",
                request.channel_id
            ),
        ));
    }
    bindings::add(bot_state, guild_id, request.channel_id, &request.handler)
        .await
        .map_err(binding_error)?;
    Ok(StatusCode::OK)
}

pub async fn unbind_message_handler(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id, handler)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bindings::remove(bot_state, guild_id, channel_id, &handler)
        .await
        .map_err(binding_error)?;
    Ok(StatusCode::OK)
}

pub async fn reset_message_handler(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id, handler)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bindings::reset(bot_state, guild_id, channel_id, &handler)
        .await
        .map_err(binding_error)?;
    Ok(StatusCode::OK)
}
