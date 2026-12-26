use crate::messagers::{Messager, MessagerCommand};
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus as _};
use crate::web::routes::discord::sendable_channels;
use anyhow::Context as _;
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
    AxumJson(mut request): AxumJson<BindRequest>,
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
    request
        .handler
        .place()
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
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
    let not_found =
        || ApiError::not_found(format!("No game named {name:?} in channel {channel_id}"));
    if let Some(config) = &request.config {
        let state = bot_state
            .messager_state(channel_id, &name)
            .ok_or_else(not_found)?;
        check_config(state, config.clone())?;
    }
    let commands = request
        .config
        .map(MessagerCommand::Configure)
        .into_iter()
        .chain(request.active.map(MessagerCommand::Activate))
        .collect();
    bot_state
        .update_messager(channel_id, &name, commands)
        .ok_or_else(not_found)??;
    Ok(StatusCode::OK)
}

/// Applies the config to a copy of the messager, because the messager itself
/// belongs to its runner, which can only log a config that fails.
fn check_config(state: serde_json::Value, config: serde_json::Value) -> Result<(), ApiError> {
    let mut copy: Box<dyn Messager> =
        serde_json::from_value(state).context("copying the messager")?;
    copy.configure(config)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(())
}

pub async fn unbind_messager(
    State(bot_state): State<Data>,
    Path((_guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bot_state.remove_messager(channel_id, name).await?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_bad_config_is_the_callers_error() {
        let state = json!({"type": "Game", "game": {
            "name": "lock",
            "settings": [{"name": "answer", "type": "text"}],
        }});
        assert!(check_config(state.clone(), json!({"answer": "tuna"})).is_ok());
        let error = check_config(state, json!({"answer": 5})).err().unwrap();
        assert_eq!(error.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            format!("{:#}", error.error),
            "setting 'answer': 5 is a number, not text"
        );
    }
}
