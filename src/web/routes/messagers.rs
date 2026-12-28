use crate::messagers::dialogues::{DialogueConfig, RunningDialogue};
use crate::messagers::games::{RunningGame, StoredValues};
use crate::messagers::{Messager, MessagerCommand, MessagerSelection};
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus as _};
use crate::web::routes::discord::{cached_guild, sendable_channels};
use anyhow::Context as _;
use axum::Json as AxumJson;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serenity::model::id::{ChannelId, GuildId};
use tokio::sync::mpsc;

#[derive(Debug, Deserialize)]
pub struct Placement {
    pub channel_id: ChannelId,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Deserialize)]
pub struct BindRequest {
    #[serde(flatten)]
    pub placement: Placement,
    pub handler: Box<dyn Messager>,
}

#[derive(Debug, Deserialize)]
pub struct BindRulesGameRequest {
    #[serde(flatten)]
    pub placement: Placement,
    pub game: String,
    #[serde(default)]
    pub settings: StoredValues,
}

#[derive(Debug, Deserialize)]
pub struct BindDialogueRequest {
    #[serde(flatten)]
    pub placement: Placement,
    pub dialogue: String,
    #[serde(flatten)]
    pub config: DialogueConfig,
}

pub async fn bind_messager(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindRequest>,
) -> Result<StatusCode, ApiError> {
    bind(bot_state, guild_id, request.placement, request.handler)
}

pub async fn bind_rules_game(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindRulesGameRequest>,
) -> Result<StatusCode, ApiError> {
    let game = bot_state
        .games
        .require(&request.game)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    let running = RunningGame::new((*game).clone(), &request.settings)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    running
        .check_guild(&*cached_guild(&bot_state, guild_id)?)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    bind(bot_state, guild_id, request.placement, Box::new(running))
}

pub async fn bind_dialogue(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindDialogueRequest>,
) -> Result<StatusCode, ApiError> {
    let dialogue = bot_state
        .dialogues
        .require(&request.dialogue)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    let running = RunningDialogue::new((*dialogue).clone(), &request.config)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    running
        .check_guild(&*cached_guild(&bot_state, guild_id)?)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    bind(bot_state, guild_id, request.placement, Box::new(running))
}

fn bind(
    bot_state: Data,
    guild_id: GuildId,
    placement: Placement,
    handler: Box<dyn Messager>,
) -> Result<StatusCode, ApiError> {
    let sendable = sendable_channels(bot_state, guild_id)?
        .iter()
        .any(|(id, _)| *id == placement.channel_id);
    if !sendable {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            anyhow::anyhow!(
                "The bot cannot send messages to channel {} in guild {guild_id}",
                placement.channel_id
            ),
        ));
    }
    bot_state
        .add_messager(
            guild_id,
            placement.channel_id,
            placement.name.clone(),
            handler,
            placement.active,
        )
        .ok_or_else(|| {
            ApiError::conflict(format!(
                "{:?} already exists in channel {}",
                placement.name, placement.channel_id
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
    Path((guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
    AxumJson(request): AxumJson<UpdateRequest>,
) -> Result<StatusCode, ApiError> {
    let send = |command| {
        let sent = bot_state.send_messager_command(
            MessagerSelection {
                guild_id: Some(guild_id),
                channel_id: Some(channel_id),
                name: Some(name.clone()),
            },
            command,
        )?;
        if sent == 0 {
            return Err(ApiError::not_found(format!(
                "There is no {name:?} in channel {channel_id}"
            )));
        }
        Ok(())
    };
    if let Some(config) = request.config {
        let (reply, mut result) = mpsc::unbounded_channel();
        send(MessagerCommand::Configure(config, reply))?;
        result
            .recv()
            .await
            .context("the messager stopped before it took the config")?
            .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    if let Some(active) = request.active {
        send(MessagerCommand::Activate(active))?;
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
