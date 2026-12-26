use crate::audio::SAMPLE_RATE;
use crate::audio::analysis::{AnalysisFrame, BANDS, DB_FLOOR, band_edges_hz};
use crate::audio::frames_to_duration;
use crate::audio::processor::FRAME_SIZE;
use crate::state::Data;
use crate::web::activity_auth;
use crate::web::error::ApiError;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::response::Response;
use serde::Deserialize;
use serenity::model::id::GuildId;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tracing::Instrument;

fn hello(voice_channel: Option<String>) -> String {
    serde_json::json!({
        "type": "hello",
        "voice_channel": voice_channel,
        "sample_rate": SAMPLE_RATE,
        "frame_ms": frames_to_duration(FRAME_SIZE as u64).as_millis(),
        "bands": BANDS,
        "band_edges_hz": band_edges_hz().to_vec(),
        "db_floor": DB_FLOOR,
        "offsets": {
            "rms": AnalysisFrame::RMS_OFFSET,
            "bands": AnalysisFrame::BANDS_OFFSET,
        },
    })
    .to_string()
}

pub async fn analysis_socket(
    ws: WebSocketUpgrade,
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<Response, ApiError> {
    let receiver = bot_state
        .analysis_stream(guild_id)
        .ok_or_else(|| ApiError::not_found(format!("No audio stream for guild {guild_id}")))?;
    let voice_channel = bot_state
        .get_voice_channel_id(guild_id)
        .await
        .and_then(|channel_id| bot_state.channel_name(guild_id, channel_id));
    let span = tracing::Span::current();
    Ok(ws.on_upgrade(|socket| stream_analysis(socket, receiver, voice_channel).instrument(span)))
}

async fn stream_analysis(
    mut socket: WebSocket,
    mut receiver: Receiver<AnalysisFrame>,
    voice_channel: Option<String>,
) {
    if socket
        .send(Message::Text(hello(voice_channel).into()))
        .await
        .is_err()
    {
        return;
    }
    loop {
        let frame = tokio::select! {
            received = receiver.recv() => match received {
                Ok(frame) => frame,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => continue,
            },
        };
        if socket
            .send(Message::Binary(Bytes::from(frame.to_bytes())))
            .await
            .is_err()
        {
            break;
        }
    }
}

#[derive(Deserialize)]
pub struct ActivityQuery {
    access_token: String,
}

pub async fn activity_analysis_socket(
    ws: WebSocketUpgrade,
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
    Query(ActivityQuery { access_token }): Query<ActivityQuery>,
) -> Result<Response, ApiError> {
    activity_auth::require_member(bot_state, guild_id, &access_token).await?;
    analysis_socket(ws, State(bot_state), Path(guild_id)).await
}
