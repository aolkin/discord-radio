use crate::bot_profile::ProfileEdit;
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus};
use anyhow::Context as _;
use axum::Json as AxumJson;
use axum::extract::multipart::MultipartError;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serenity::builder::CreateAttachment;
use serenity::model::channel::ChannelType;
use serenity::model::id::{ChannelId, GuildId};
use serenity::model::permissions::Permissions;

#[derive(Debug, Serialize, Deserialize)]
pub struct GuildResponse {
    pub guild_id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GuildsResponse {
    pub guilds: Vec<GuildResponse>,
}

pub async fn get_guilds(
    State(bot_state): State<Data>,
) -> Result<AxumJson<GuildsResponse>, ApiError> {
    let cache = ready_cache(&bot_state)?;
    let mut guilds: Vec<_> = cache
        .guilds()
        .into_iter()
        .filter_map(|id| cache.guild(id).map(|g| (id, g.name.clone())))
        .collect();
    guilds.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then(a.0.cmp(&b.0))
    });

    Ok(AxumJson(GuildsResponse {
        guilds: guilds
            .into_iter()
            .map(|(id, name)| GuildResponse {
                guild_id: id.to_string(),
                name,
            })
            .collect(),
    }))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ChannelResponse {
    pub channel_id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ChannelsResponse {
    pub channels: Vec<ChannelResponse>,
}

fn ready_cache(bot_state: &Data) -> Result<&std::sync::Arc<serenity::cache::Cache>, ApiError> {
    bot_state.cache.get().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            anyhow::anyhow!("The Discord cache is not ready yet"),
        )
    })
}

fn unknown_guild(guild_id: GuildId) -> ApiError {
    ApiError::not_found(format!("Guild {guild_id} is not known to the bot"))
}

fn require_guild(bot_state: &Data, guild_id: GuildId) -> Result<(), ApiError> {
    match ready_cache(bot_state)?.guild(guild_id) {
        Some(_) => Ok(()),
        None => Err(unknown_guild(guild_id)),
    }
}

pub async fn load_guild(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<StatusCode, ApiError> {
    require_guild(&bot_state, guild_id)?;
    let (_, loaded) = bot_state
        .load(guild_id)
        .await
        .with_context(|| format!("Failed to load guild {guild_id}"))?;
    if !loaded {
        return Err(ApiError::conflict(format!(
            "Guild {guild_id} is already active"
        )));
    }
    Ok(StatusCode::OK)
}

pub async fn unload_guild(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<StatusCode, ApiError> {
    require_guild(&bot_state, guild_id)?;
    bot_state.unload(guild_id).await;
    Ok(StatusCode::OK)
}

fn permitted_channels(
    bot_state: Data,
    guild_id: GuildId,
    kind: ChannelType,
    required: Permissions,
) -> Result<Vec<(ChannelId, String)>, ApiError> {
    let cache = ready_cache(&bot_state)?;
    let guild = cache
        .guild(guild_id)
        .ok_or_else(|| unknown_guild(guild_id))?;
    let member = guild.members.get(&bot_state.bot_user_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            anyhow::anyhow!("The bot member of guild {guild_id} is not cached"),
        )
    })?;

    let mut channels: Vec<_> = guild
        .channels
        .values()
        .filter(|c| c.kind == kind)
        .filter(|c| guild.user_permissions_in(c, member).contains(required))
        .collect();
    channels.sort_by_key(|c| (c.position, c.id));

    Ok(channels
        .into_iter()
        .map(|c| (c.id, c.name.clone()))
        .collect())
}

pub fn sendable_channels(
    bot_state: Data,
    guild_id: GuildId,
) -> Result<Vec<(ChannelId, String)>, ApiError> {
    permitted_channels(
        bot_state,
        guild_id,
        ChannelType::Text,
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES,
    )
}

fn joinable_channels(
    bot_state: Data,
    guild_id: GuildId,
) -> Result<Vec<(ChannelId, String)>, ApiError> {
    permitted_channels(
        bot_state,
        guild_id,
        ChannelType::Voice,
        Permissions::VIEW_CHANNEL | Permissions::CONNECT,
    )
}

fn channels_response(channels: Vec<(ChannelId, String)>) -> AxumJson<ChannelsResponse> {
    AxumJson(ChannelsResponse {
        channels: channels
            .into_iter()
            .map(|(id, name)| ChannelResponse {
                channel_id: id.to_string(),
                name,
            })
            .collect(),
    })
}

pub async fn get_sendable_channels(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<ChannelsResponse>, ApiError> {
    Ok(channels_response(sendable_channels(bot_state, guild_id)?))
}

pub async fn get_voice_channels(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<ChannelsResponse>, ApiError> {
    Ok(channels_response(joinable_channels(bot_state, guild_id)?))
}

pub async fn join_voice_channel(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id)): Path<(GuildId, ChannelId)>,
) -> Result<StatusCode, ApiError> {
    let joinable = joinable_channels(bot_state, guild_id)?
        .iter()
        .any(|(id, _)| *id == channel_id);
    if !joinable {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            anyhow::anyhow!("The bot cannot join voice channel {channel_id} in guild {guild_id}"),
        ));
    }

    bot_state
        .join_voice_channel(guild_id, channel_id)
        .await
        .with_context(|| format!("Failed to join voice channel {channel_id}"))?;

    Ok(StatusCode::OK)
}

pub async fn leave_voice_channel(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> StatusCode {
    bot_state.leave_voice(guild_id).await;
    StatusCode::OK
}

const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_SEND_BODY_BYTES: usize = MAX_ATTACHMENT_BYTES + 1024 * 1024;

#[derive(Default)]
struct SendChannelMessageForm {
    message: Option<String>,
    title: Option<String>,
    description: Option<String>,
    spoiler: bool,
    image: Option<(String, Vec<u8>)>,
}

async fn read_send_form(mut multipart: Multipart) -> Result<SendChannelMessageForm, ApiError> {
    let multipart_error = |e: MultipartError| ApiError::new(e.status(), e);
    let mut form = SendChannelMessageForm::default();
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("message") => form.message = Some(field.text().await.map_err(multipart_error)?),
            Some("title") => form.title = Some(field.text().await.map_err(multipart_error)?),
            Some("description") => {
                form.description = Some(field.text().await.map_err(multipart_error)?);
            }
            Some("spoiler") => {
                form.spoiler = field.text().await.map_err(multipart_error)? == "true";
            }
            Some("image") => {
                let filename = field
                    .file_name()
                    .filter(|name| !name.is_empty() && !name.contains(['/', '\\']) && *name != "..")
                    .map(str::to_string)
                    .ok_or_else(|| ApiError::bad_request("The image needs a plain filename"))?;
                let is_image = field
                    .content_type()
                    .is_some_and(|content_type| content_type.starts_with("image/"));
                if !is_image {
                    return Err(ApiError::bad_request("The attachment must be an image"));
                }
                let data = field.bytes().await.map_err(multipart_error)?;
                if data.len() > MAX_ATTACHMENT_BYTES {
                    return Err(ApiError::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        anyhow::anyhow!(
                            "The image must be at most {} MiB",
                            MAX_ATTACHMENT_BYTES / (1024 * 1024)
                        ),
                    ));
                }
                form.image = Some((filename, data.to_vec()));
            }
            _ => {}
        }
    }
    Ok(form)
}

pub async fn send_channel_message(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id)): Path<(GuildId, ChannelId)>,
    multipart: Multipart,
) -> Result<StatusCode, ApiError> {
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

    let form = read_send_form(multipart).await?;

    let mut create_message =
        crate::commands::message::build_message(form.message, form.title, form.description);
    if let Some((filename, data)) = form.image {
        let filename = if form.spoiler {
            format!("SPOILER_{filename}")
        } else {
            filename
        };
        create_message = create_message.add_file(CreateAttachment::bytes(data, filename));
    }

    channel_id
        .send_message(crate::web::http(), create_message)
        .await
        .map_err(discord_error)?;

    Ok(StatusCode::OK)
}

pub async fn get_bot_profile(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<serde_json::Value>, ApiError> {
    let member = crate::web::http()
        .get_member(guild_id, bot_state.bot_user_id)
        .await
        .map_err(discord_error)?;

    Ok(AxumJson(serde_json::json!({
        "nick": member.nick,
        "avatar_url": member.avatar_url(),
        "banner_url": member.banner_url(),
    })))
}

pub async fn set_bot_profile(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(edit): AxumJson<ProfileEdit>,
) -> Result<StatusCode, ApiError> {
    if edit.is_empty() {
        return Err(ApiError::bad_request(
            "Provide at least one of nick, avatar, banner (empty resets it)",
        ));
    }
    let body = edit
        .into_body(&bot_state.file_resolver)
        .await
        .status(StatusCode::BAD_REQUEST)?;

    crate::web::http()
        .edit_member_me(guild_id, &body, None)
        .await
        .map_err(discord_error)?;

    Ok(StatusCode::OK)
}

fn discord_error(e: serenity::Error) -> ApiError {
    match e {
        serenity::Error::Http(e) => {
            let (status, context) = match e.status_code() {
                Some(StatusCode::TOO_MANY_REQUESTS) => (
                    StatusCode::TOO_MANY_REQUESTS,
                    "Discord is rate limiting this request; wait a bit and retry",
                ),
                Some(status) if status.is_client_error() => {
                    (StatusCode::BAD_REQUEST, "Discord rejected the request")
                }
                _ => (StatusCode::SERVICE_UNAVAILABLE, "Discord request failed"),
            };
            ApiError::new(status, anyhow::Error::new(e).context(context))
        }
        serenity::Error::Model(e) => ApiError::new(StatusCode::BAD_REQUEST, e),
        e => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            anyhow::Error::msg(e.to_string()).context("Discord request failed"),
        ),
    }
}
