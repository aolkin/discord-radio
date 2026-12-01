use crate::audio::dj::manager::{DJCommand, SignalPresetRequest};
use crate::audio::dj::tiered::{ConfigurableTier, Tier};
use crate::audio::presets::{EffectEdit, SignalParameters};
use crate::state::Data;
use crate::web::state_snapshot::BotSnapshot;
use anyhow::Context;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serenity::model::id::GuildId;
use tokio::sync::oneshot;
use tokio::time::{Duration, interval};
use tracing::Instrument;

#[derive(Debug, Deserialize)]
struct ClientMessage {
    guild_id: GuildId,
    #[serde(flatten)]
    action: ClientAction,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientAction {
    EditLiveSignal { edits: Vec<EffectEdit> },
    LoadLiveSignal { signal_preset: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMessage {
    Snapshot(BotSnapshot),
    SignalParameters {
        guild_id: String,
        parameters: SignalParameters,
    },
    Error {
        guild_id: Option<String>,
        message: String,
    },
}

pub async fn websocket_handler(ws: WebSocketUpgrade, State(bot_state): State<Data>) -> Response {
    let span = tracing::Span::current();
    ws.on_upgrade(|socket| handle_socket(socket, bot_state).instrument(span))
}

async fn handle_socket(mut socket: WebSocket, bot_state: Data) {
    let mut interval = interval(Duration::from_secs(1));

    loop {
        let message = tokio::select! {
            _ = interval.tick() => ServerMessage::Snapshot(BotSnapshot::capture(&bot_state).await),
            received = socket.recv() => match received {
                Some(Ok(Message::Text(text))) => match handle_message(bot_state, &text).await {
                    Ok(reply) => reply,
                    Err((guild_id, e)) => ServerMessage::Error {
                        guild_id: guild_id.map(|id| id.to_string()),
                        message: format!("{e:#}"),
                    },
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => continue,
            },
        };

        let json = match serde_json::to_string(&message) {
            Ok(j) => j,
            Err(e) => {
                tracing::error!("Failed to serialize WebSocket message: {e:#}");
                continue;
            }
        };

        if socket.send(Message::Text(json.into())).await.is_err() {
            break;
        }
    }
    tracing::debug!("WebSocket client disconnected");
}

async fn handle_message(
    bot_state: Data,
    text: &str,
) -> Result<ServerMessage, (Option<GuildId>, anyhow::Error)> {
    let ClientMessage { guild_id, action } = serde_json::from_str(text)
        .context("reading WebSocket message")
        .map_err(|e| (None, e))?;
    bot_state.touch(guild_id);
    let parameters = handle_action(bot_state, guild_id, action)
        .await
        .map_err(|e| (Some(guild_id), e))?;
    Ok(ServerMessage::SignalParameters {
        guild_id: guild_id.to_string(),
        parameters,
    })
}

async fn handle_action(
    bot_state: Data,
    guild_id: GuildId,
    action: ClientAction,
) -> anyhow::Result<SignalParameters> {
    let radio = bot_state.require_radio(guild_id)?;
    match action {
        ClientAction::EditLiveSignal { edits } => {
            let active = radio.dj_manager.state().read().await.signal_preset();
            if active.tier != Tier::Override || active.remaining.is_some() {
                set_override(bot_state, guild_id, active.value.name, false)?;
                dj_synced(bot_state, guild_id).await?;
            }
            let mut processor = radio.audio_processor.write().await;
            processor.apply_edits(edits)?;
            Ok(processor.current_preset().clone())
        }
        ClientAction::LoadLiveSignal { signal_preset } => {
            set_override(bot_state, guild_id, signal_preset, true)?;
            dj_synced(bot_state, guild_id).await?;
            let processor = radio.audio_processor.read().await;
            Ok(processor.current_preset().clone())
        }
    }
}

fn set_override(
    bot_state: Data,
    guild_id: GuildId,
    preset: String,
    force: bool,
) -> anyhow::Result<()> {
    let request = SignalPresetRequest {
        tier: ConfigurableTier::Override,
        preset: Some(preset),
        fade_duration: None,
        duration: None,
        force,
    };
    garde::Validate::validate_with(&request, &bot_state)?;
    bot_state
        .send_to_dj(guild_id, request.into())
        .context("updating the signal preset override")
}

async fn dj_synced(bot_state: Data, guild_id: GuildId) -> anyhow::Result<()> {
    let (applied, synced) = oneshot::channel();
    bot_state
        .send_to_dj(guild_id, DJCommand::Sync(applied))
        .context("waiting for the DJ to apply the signal preset override")?;
    synced
        .await
        .context("the DJ stopped before applying the signal preset override")
}
