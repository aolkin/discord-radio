use crate::state::Data;
use crate::web::state_snapshot::BotSnapshot;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Json, Response};

pub async fn get_status(State(bot_state): State<Data>) -> Json<BotSnapshot> {
    let snapshot = BotSnapshot::capture(&bot_state).await;
    Json(snapshot)
}

pub async fn health() -> impl IntoResponse {
    (StatusCode::OK, "OK")
}

pub async fn metrics() -> Response {
    match crate::metrics::render_prometheus() {
        Some(Ok(body)) => (
            [(
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            )],
            body,
        )
            .into_response(),
        Some(Err(e)) => {
            tracing::error!("Failed to render metrics: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(target_os = "linux")]
pub async fn heap_profile() -> Response {
    match crate::jemalloc::dump_heap_profile().await {
        Ok(body) => ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response(),
        Err(e) => {
            tracing::error!("Failed to dump heap profile: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub async fn heap_profile() -> Response {
    StatusCode::NOT_IMPLEMENTED.into_response()
}
