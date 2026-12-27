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
pub struct BindRequest {
    pub channel_id: ChannelId,
    pub name: String,
    pub handler: Box<dyn Messager>,
    pub active: bool,
}

#[derive(Debug, Deserialize)]
pub struct BindRulesGameRequest {
    pub channel_id: ChannelId,
    pub name: String,
    pub game: String,
    #[serde(default)]
    pub settings: StoredValues,
    pub active: bool,
}

pub async fn bind_messager(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<BindRequest>,
) -> Result<StatusCode, ApiError> {
    bind(bot_state, guild_id, request)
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
    bind(
        bot_state,
        guild_id,
        BindRequest {
            channel_id: request.channel_id,
            name: request.name,
            handler: Box::new(running),
            active: request.active,
        },
    )
}

fn bind(bot_state: Data, guild_id: GuildId, request: BindRequest) -> Result<StatusCode, ApiError> {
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
                "No game named {name:?} in channel {channel_id}"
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
    let mut commands = Vec::new();
    let mut configured = None;
    if let Some(config) = request.config {
        let (reply, result) = oneshot::channel();
        commands.push(MessagerCommand::Configure(config, reply));
        configured = Some(result);
    }
    commands.extend(request.active.map(MessagerCommand::Activate));
    bot_state
        .update_messager(channel_id, &name, commands)
        .ok_or_else(not_found)??;
    if let Some(result) = configured {
        // The game's rules can change after the check above, so the config can still fail.
        result
            .await
            .context("the game stopped before it took the settings")?
            .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    Ok(StatusCode::OK)
}

/// Applies the config to a copy of the messager, because the messager itself
/// belongs to its runner, which cannot check it against the guild.
fn check_config(
    state: serde_json::Value,
    config: serde_json::Value,
) -> Result<Box<dyn Messager>, ApiError> {
    let mut copy: Box<dyn Messager> =
        serde_json::from_value(state).context("copying the messager")?;
    copy.configure(config)
        .status(StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(copy)
}

pub async fn unbind_messager(
    State(bot_state): State<Data>,
    Path((_guild_id, channel_id, name)): Path<(GuildId, ChannelId, String)>,
) -> Result<StatusCode, ApiError> {
    bot_state.remove_messager(channel_id, name).await?;
    Ok(StatusCode::OK)
}
