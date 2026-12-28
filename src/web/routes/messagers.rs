use crate::messagers::games::hidden_message::HiddenMessage;
use crate::messagers::games::{GameDefinition, RunningGame, StoredValues};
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
use tokio::sync::oneshot;

#[derive(Debug, Deserialize)]
pub struct BindRequest {
    pub channel_id: ChannelId,
    pub name: String,
    pub active: bool,
    pub game: Option<GameDefinition>,
    #[serde(default)]
    pub settings: StoredValues,
    pub handler: Option<HandWrittenGame>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub enum HandWrittenGame {
    HiddenMessage(HiddenMessage),
}

fn new_messager(
    game: Option<GameDefinition>,
    settings: &StoredValues,
    handler: Option<HandWrittenGame>,
) -> Result<Box<dyn Messager>, ApiError> {
    match (game, handler) {
        (Some(game), None) => {
            let running =
                RunningGame::new(game, settings).status(StatusCode::UNPROCESSABLE_ENTITY)?;
            Ok(Box::new(running))
        }
        (None, Some(HandWrittenGame::HiddenMessage(game))) => Ok(Box::new(game)),
        _ => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            anyhow::anyhow!("Give either a game or a handler"),
        )),
    }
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
    let handler = new_messager(request.game, &request.settings, request.handler)?;
    bot_state
        .add_messager(
            guild_id,
            request.channel_id,
            request.name.clone(),
            handler,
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
    let send = |command| {
        bot_state
            .update_messager(channel_id, &name, command)
            .ok_or_else(|| {
                ApiError::not_found(format!("No game named {name:?} in channel {channel_id}"))
            })
    };
    if let Some(config) = request.config {
        let (reply, result) = oneshot::channel();
        send(MessagerCommand::Configure(config, reply))??;
        result
            .await
            .context("the game stopped before it took the settings")?
            .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    if let Some(active) = request.active {
        send(MessagerCommand::Activate(active))??;
    }
    Ok(StatusCode::OK)
}

pub async fn unbind_messager(
    State(bot_state): State<Data>,
    Path((_guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bot_state.remove_messager(channel_id, name).await?;
    Ok(StatusCode::OK)
}
