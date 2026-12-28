use crate::state::Data;
use crate::web::error::{ApiError, WithStatus};
use anyhow::Context;
use axum::Json;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serenity::model::id::{GuildId, UserId};
use std::sync::LazyLock;

const DISCORD_API: &str = "https://discord.com/api/v10";

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);

pub struct OAuthApp {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Deserialize)]
pub struct TokenRequest {
    code: String,
}

#[derive(Serialize, Deserialize)]
pub struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: UserId,
}

pub async fn token(
    app: &'static OAuthApp,
    Json(TokenRequest { code }): Json<TokenRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    let response = CLIENT
        .post(format!("{DISCORD_API}/oauth2/token"))
        .form(&[
            ("client_id", app.client_id.as_str()),
            ("client_secret", app.client_secret.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
        ])
        .send()
        .await
        .context("Failed to reach Discord")?
        .error_for_status()
        .context("Discord rejected the authorization code")
        .status(StatusCode::UNAUTHORIZED)?
        .json()
        .await
        .context("Failed to read the Discord token response")?;
    Ok(Json(response))
}

pub async fn require_member(
    bot_state: Data,
    guild_id: GuildId,
    access_token: &str,
) -> Result<(), ApiError> {
    let user: DiscordUser = CLIENT
        .get(format!("{DISCORD_API}/users/@me"))
        .bearer_auth(access_token)
        .send()
        .await
        .context("Failed to reach Discord")?
        .error_for_status()
        .context("Discord rejected the access token")
        .status(StatusCode::UNAUTHORIZED)?
        .json()
        .await
        .context("Failed to read the Discord user")?;
    if bot_state
        .cache
        .get()
        .and_then(|cache| cache.guild(guild_id))
        .is_some_and(|guild| guild.members.contains_key(&user.id))
    {
        return Ok(());
    }
    crate::web::http()
        .get_member(guild_id, user.id)
        .await
        .with_context(|| format!("User {} is not a member of guild {guild_id}", user.id))
        .status(StatusCode::FORBIDDEN)?;
    Ok(())
}
