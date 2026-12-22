use crate::messagers::{Messager, MessagerCommand};
use crate::state::Data;
use crate::web::error::ApiError;
use crate::web::routes::discord::sendable_channels;
use axum::Json as AxumJson;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serenity::model::id::{ChannelId, GuildId};

#[derive(Debug, Deserialize)]
pub struct BindRequest {
    pub channel_id: ChannelId,
    pub name: String,
    pub handler: Box<dyn Messager>,
    pub active: bool,
}

pub async fn bind_messager(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindRequest>,
) -> Result<StatusCode, ApiError> {
    let sendable = sendable_channels(bot_state, guild_id)?
        .iter()
        .any(|(id, _)| *id == request.channel_id);
    if !sendable {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            anyhow::anyhow!(
                "The bot cannot send messages to channel {} in guild {guild_id}",
                request.channel_id
            ),
        ));
    }
    bot_state
        .add_messager(
            guild_id,
            request.channel_id,
            request.name.clone(),
            request.handler,
            request.active,
        )
        .ok_or_else(|| {
            ApiError::conflict(format!(
                "A game named {:?} already exists in channel {}",
                request.name, request.channel_id
            ))
        })??;
    Ok(StatusCode::OK)
}

#[derive(Debug, Deserialize)]
pub struct UpdateRequest {
    pub active: Option<bool>,
    pub config: Option<serde_json::Value>,
}

pub async fn update_messager(
    State(bot_state): State<Data>,
    Path((_guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
    AxumJson(request): AxumJson<UpdateRequest>,
) -> Result<StatusCode, ApiError> {
    let commands = request
        .config
        .map(MessagerCommand::Configure)
        .into_iter()
        .chain(request.active.map(MessagerCommand::Activate))
        .collect();
    bot_state
        .update_messager(channel_id, &name, commands)
        .ok_or_else(|| {
            ApiError::not_found(format!("No game named {name:?} in channel {channel_id}"))
        })??;
    Ok(StatusCode::OK)
}

pub async fn unbind_messager(
    State(bot_state): State<Data>,
    Path((_guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bot_state.remove_messager(channel_id, name).await?;
    Ok(StatusCode::OK)
}
