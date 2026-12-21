use crate::audio::dj::manager::{
    AdvanceDjStateRequest, ChannelStatusRequest, ConfigureRequest, DJCommand, DjBusy, IdleRequest,
    SignalPresetRequest, TrackRequest, TtsMessageRequest,
};
use crate::state::{Data, GuildInactive};
use crate::web::error::ApiError;
use crate::web::routes::discord::sendable_channels;
use axum::Json as AxumJson;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum_valid::Garde;
use serde::Deserialize;
use serenity::model::id::{ChannelId, GuildId};

pub async fn advance_dj_state(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<AdvanceDjStateRequest>>,
) -> Result<StatusCode, ApiError> {
    send_dj_command(
        &bot_state,
        guild_id,
        DJCommand::ForceAdvance(request.playlist),
    )
}

fn send_dj_command(
    bot_state: &Data,
    guild_id: GuildId,
    command: DJCommand,
) -> Result<StatusCode, ApiError> {
    let sent = bot_state
        .require_radio(guild_id)
        .map_err(ApiError::inactive)?
        .dj_manager
        .send(command)
        .map_err(|e| {
            let status = if e.is::<DjBusy>() {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            ApiError::new(
                status,
                e.context(format!("Failed to send DJ command for guild {guild_id}")),
            )
        })?;
    if !sent {
        return Err(ApiError::inactive(GuildInactive(guild_id)));
    }
    Ok(StatusCode::OK)
}

fn invalid_request(error: impl Into<anyhow::Error>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, error)
}

pub async fn play_tts_message(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<TtsMessageRequest>>,
) -> Result<StatusCode, ApiError> {
    send_dj_command(&bot_state, guild_id, DJCommand::ForceTtsMessage(request))
}

pub async fn play_track(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<TrackRequest>>,
) -> Result<StatusCode, ApiError> {
    bot_state
        .file_resolver
        .resolve(&request.filename)
        .await
        .map_err(ApiError::object_store)?;

    send_dj_command(&bot_state, guild_id, DJCommand::ForceTrack(request))
}

pub async fn force_dj_idle(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<IdleRequest>>,
) -> Result<StatusCode, ApiError> {
    send_dj_command(&bot_state, guild_id, DJCommand::ForceIdle(request))
}

pub async fn configure_dj(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<ConfigureRequest>,
) -> Result<StatusCode, ApiError> {
    let command = request.into_command(bot_state).map_err(invalid_request)?;
    send_dj_command(&bot_state, guild_id, command)
}

pub async fn set_dj_preset(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<SignalPresetRequest>>,
) -> Result<StatusCode, ApiError> {
    send_dj_command(
        &bot_state,
        guild_id,
        request
            .try_into()
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?,
    )
}

#[derive(Debug, Deserialize)]
pub struct AnnouncementChannelRequest {
    pub channel_id: ChannelId,
}

pub async fn add_announcement_channel(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<AnnouncementChannelRequest>,
) -> Result<StatusCode, ApiError> {
    let channel_id = request.channel_id;
    let sendable = sendable_channels(bot_state, guild_id)?
        .iter()
        .any(|(id, _)| *id == channel_id);
    if !sendable {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            anyhow::anyhow!(
                "The bot cannot send messages to channel {channel_id} in guild {guild_id}"
            ),
        ));
    }
    send_dj_command(
        &bot_state,
        guild_id,
        DJCommand::AddAnnouncementChannel(channel_id),
    )
}

pub async fn remove_announcement_channel(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id)): Path<(GuildId, ChannelId)>,
) -> Result<StatusCode, ApiError> {
    let listed = bot_state
        .require_radio(guild_id)
        .map_err(ApiError::inactive)?
        .dj_manager
        .state()
        .read()
        .await
        .announcement_channels
        .contains(&channel_id);
    if !listed {
        return Err(ApiError::not_found(format!(
            "Channel {channel_id} is not an announcement channel in guild {guild_id}"
        )));
    }
    send_dj_command(
        &bot_state,
        guild_id,
        DJCommand::RemoveAnnouncementChannel(channel_id),
    )
}

pub async fn set_dj_channel_status(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Garde(AxumJson(request)): Garde<AxumJson<ChannelStatusRequest>>,
) -> Result<StatusCode, ApiError> {
    send_dj_command(
        &bot_state,
        guild_id,
        request
            .try_into()
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?,
    )
}

#[derive(Debug, Deserialize)]
pub struct ScheduleRequest {
    pub schedule: Option<String>,
}

pub async fn set_dj_schedule(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<ScheduleRequest>,
) -> Result<StatusCode, ApiError> {
    let name = request.schedule.unwrap_or_default();
    bot_state
        .schedule_choices
        .set(bot_state, guild_id, &name)
        .await
        .map_err(invalid_request)?;
    Ok(StatusCode::OK)
}
