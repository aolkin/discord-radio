use crate::audio::analysis::waveform::{CAPACITY, COLUMN_MS, WaveformHistory};
use crate::state::Data;
use crate::web::error::ApiError;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::response::Response;
use serenity::model::id::GuildId;
use tokio::sync::watch::Receiver;
use tracing::Instrument;

fn hello() -> String {
    serde_json::json!({
        "type": "hello",
        "column_ms": COLUMN_MS,
        "capacity": CAPACITY,
    })
    .to_string()
}

pub async fn waveform_socket(
    ws: WebSocketUpgrade,
    State(bot_state): State<Data>,
    Path(guild_id): Path<GuildId>,
) -> Result<Response, ApiError> {
    let history = bot_state
        .waveform_history(guild_id)
        .ok_or_else(|| ApiError::not_found(format!("No audio stream for guild {guild_id}")))?;
    let span = tracing::Span::current();
    Ok(ws.on_upgrade(|socket| stream_waveform(socket, history).instrument(span)))
}

async fn stream_waveform(mut socket: WebSocket, mut history: Receiver<WaveformHistory>) {
    if socket.send(Message::Text(hello().into())).await.is_err() {
        return;
    }
    let mut next = 0;
    loop {
        // The borrow blocks the audio generation, so it ends before any await.
        let messages = history.borrow_and_update().messages_since(&mut next);
        for message in messages {
            if socket
                .send(Message::Binary(Bytes::from(message)))
                .await
                .is_err()
            {
                return;
            }
        }
        tokio::select! {
            changed = history.changed() => if changed.is_err() {
                break;
            },
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
}
