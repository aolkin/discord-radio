use crate::audio::SAMPLE_RATE;
use crate::audio::analysis::{AnalysisFrame, BANDS, DB_FLOOR, band_edges_hz};
use crate::audio::frames_to_duration;
use crate::audio::processor::FRAME_SIZE;
use crate::state::Data;
use crate::web::error::ApiError;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::response::Response;
use serenity::model::id::GuildId;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tracing::Instrument;

fn hello() -> String {
    serde_json::json!({
        "type": "hello",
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
    let span = tracing::Span::current();
    Ok(ws.on_upgrade(|socket| stream_analysis(socket, receiver).instrument(span)))
}

async fn stream_analysis(mut socket: WebSocket, mut receiver: Receiver<AnalysisFrame>) {
    if socket.send(Message::Text(hello().into())).await.is_err() {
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
