use crate::state::Data;
use crate::web::activity_auth::{self, OAuthApp};
use crate::web::server::request_span;
use crate::web::{analysis_socket, routes};
use anyhow::Context;
use axum::{
    Router, middleware,
    routing::{get, post},
};
use std::net::SocketAddr;

pub async fn run_public_server(bot_state: Data, port: u16, oauth: OAuthApp) -> anyhow::Result<()> {
    let oauth: &'static OAuthApp = Box::leak(Box::new(oauth));
    let activity = routes::pages::render_activity(&oauth.client_id)
        .context("Failed to render the Activity page")?;

    let app = Router::new()
        .route("/", get(move || std::future::ready(activity.clone())))
        .route("/static/{*path}", get(routes::pages::static_file))
        .route(
            "/token",
            post(move |body| activity_auth::token(oauth, body)),
        )
        .route(
            "/guilds/{guild_id}/analysis",
            get(analysis_socket::activity_analysis_socket),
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
