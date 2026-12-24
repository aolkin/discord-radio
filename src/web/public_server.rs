use crate::state::Data;
use crate::web::server::request_span;
use crate::web::{analysis_socket, routes};
use anyhow::Context;
use axum::{Router, middleware, routing::get};
use std::net::SocketAddr;

pub async fn run_public_server(
    bot_state: Data,
    port: u16,
    discord_client_id: &str,
) -> anyhow::Result<()> {
    let activity = routes::pages::render_activity(discord_client_id)
        .context("Failed to render the Activity page")?;

    let app = Router::new()
        .route("/", get(move || std::future::ready(activity.clone())))
        .route("/static/{*path}", get(routes::pages::static_file))
        .route(
            "/guilds/{guild_id}/analysis",
            get(analysis_socket::analysis_socket),
        )
        .route_layer(middleware::from_fn(request_span))
        .with_state(bot_state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind the public port {port}"))?;
    tracing::info!("Public server listening on http://{addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
