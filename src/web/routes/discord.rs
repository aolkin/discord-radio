use crate::bot_profile::ProfileEdit;
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus};
use anyhow::Context as _;
use axum::Json as AxumJson;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serenity::builder::CreateAttachment;
use serenity::cache::GuildRef;
use serenity::model::channel::ChannelType;
use serenity::model::id::{ChannelId, GuildId};
use serenity::model::permissions::Permissions;
use std::cmp::Reverse;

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

pub fn cached_guild(bot_state: &Data, guild_id: GuildId) -> Result<GuildRef<'_>, ApiError> {
    ready_cache(bot_state)?
        .guild(guild_id)
        .ok_or_else(|| unknown_guild(guild_id))
}

pub async fn load_guild(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<StatusCode, ApiError> {
    cached_guild(&bot_state, guild_id)?;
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
    cached_guild(&bot_state, guild_id)?;
    bot_state.unload(guild_id).await;
    Ok(StatusCode::OK)
}

fn permitted_channels(
    bot_state: Data,
    guild_id: GuildId,
    kind: ChannelType,
    required: Permissions,
) -> Result<Vec<(ChannelId, String)>, ApiError> {
    let guild = cached_guild(&bot_state, guild_id)?;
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

#[derive(Debug, Serialize, Deserialize)]
pub struct RoleResponse {
    pub role_id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RolesResponse {
    pub roles: Vec<RoleResponse>,
}

pub async fn get_roles(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<RolesResponse>, ApiError> {
    let guild = cached_guild(&bot_state, guild_id)?;
    let mut roles: Vec<_> = guild
        .roles
        .values()
        .filter(|role| role.id != guild_id.everyone_role())
        .collect();
    roles.sort_by_key(|role| (Reverse(role.position), role.id));

    Ok(AxumJson(RolesResponse {
        roles: roles
            .into_iter()
            .map(|role| RoleResponse {
                role_id: role.id.to_string(),
                name: role.name.clone(),
            })
            .collect(),
    }))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MemberResponse {
    pub user_id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MembersResponse {
    pub members: Vec<MemberResponse>,
}

pub async fn get_members(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<MembersResponse>, ApiError> {
    let guild = cached_guild(&bot_state, guild_id)?;
    let mut members: Vec<_> = guild.members.values().collect();
    members.sort_by_key(|member| (member.display_name().to_lowercase(), member.user.id));

    Ok(AxumJson(MembersResponse {
        members: members
            .into_iter()
            .map(|member| MemberResponse {
                user_id: member.user.id.to_string(),
                name: member.display_name().to_string(),
            })
            .collect(),
    }))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EmojiResponse {
    /// The emoji as message text.
    pub emoji: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EmojisResponse {
    pub emojis: Vec<EmojiResponse>,
}

pub async fn get_emojis(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<AxumJson<EmojisResponse>, ApiError> {
    let guild = cached_guild(&bot_state, guild_id)?;
    let mut emojis: Vec<_> = guild
        .emojis
        .values()
        .filter(|emoji| emoji.available)
        .collect();
    emojis.sort_by_key(|emoji| (emoji.name.to_lowercase(), emoji.id));

    Ok(AxumJson(EmojisResponse {
        emojis: emojis
            .into_iter()
            .map(|emoji| EmojiResponse {
                emoji: emoji.to_string(),
                name: emoji.name.clone(),
            })
            .collect(),
    }))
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

    bot_state.set_auto_voice_channel(guild_id, None).await?;
    bot_state
        .join_voice_channel(guild_id, channel_id)
        .await
        .with_context(|| format!("Failed to join voice channel {channel_id}"))?;

    Ok(StatusCode::OK)
}

pub async fn leave_voice_channel(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<StatusCode, ApiError> {
    bot_state.set_auto_voice_channel(guild_id, None).await?;
    bot_state.leave_voice(guild_id).await;
    Ok(StatusCode::OK)
}

#[derive(Debug, Deserialize)]
pub struct SendChannelMessageRequest {
    pub message: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub spoiler: bool,
}

async fn load_attachment(
    bot_state: &Data,
    key: &str,
    filename: String,
    spoiler: bool,
) -> Result<CreateAttachment, ApiError> {
    if filename.is_empty() {
        return Err(ApiError::bad_request("An image needs a filename"));
    }
    let bytes = bot_state
        .file_resolver
        .resolve_contents(&format!("s3://{key}"))
        .await
        .map_err(ApiError::object_store)?;
    let filename = if spoiler {
        format!("SPOILER_{filename}")
    } else {
        filename
    };
    Ok(CreateAttachment::bytes(bytes, filename))
}

pub async fn send_channel_message(
    State(bot_state): State<Data>,
    Path((guild_id, channel_id)): Path<(GuildId, ChannelId)>,
    AxumJson(request): AxumJson<SendChannelMessageRequest>,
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

    let mut create_message = crate::commands::message::build_message(
        request.message,
        request.title,
        request.description,
    );
    if !request.image.is_empty() {
        let attachment = load_attachment(
            &bot_state,
            &request.image,
            request.filename,
            request.spoiler,
        )
        .await?;
        create_message = create_message.add_file(attachment);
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

#[derive(Debug, Deserialize)]
pub struct AutoModeRequest {
    pub channel_id: Option<ChannelId>,
}

pub async fn set_auto_mode(
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    AxumJson(request): AxumJson<AutoModeRequest>,
) -> Result<StatusCode, ApiError> {
    bot_state
        .set_auto_voice_channel(guild_id, request.channel_id)
        .await?;
    Ok(StatusCode::OK)
}
