use axum::extract::Path;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{Html, IntoResponse};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "portal/dist/"]
#[allow_missing = true]
struct PortalFiles;

const BOT_NAME_PLACEHOLDER: &str = "__BOT_NAME__";
const CLIENT_ID_PLACEHOLDER: &str = "__DISCORD_CLIENT_ID__";

fn serve(path: &str) -> Result<impl IntoResponse + use<>, StatusCode> {
    let file = PortalFiles::get(&format!("static/{path}")).ok_or(StatusCode::NOT_FOUND)?;
    let content_type = format!("{}; charset=utf-8", file.metadata.mimetype());
    Ok(([(CONTENT_TYPE, content_type)], file.data))
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render(page: &str, placeholder: &str, value: &str) -> anyhow::Result<Html<String>> {
    let file = PortalFiles::get(page)
        .ok_or_else(|| anyhow::anyhow!("{page} is missing from the embedded files"))?;
    let html = std::str::from_utf8(&file.data)?;
    Ok(Html(html.replace(placeholder, &escape_html(value))))
}

pub fn render_index(bot_name: &str) -> anyhow::Result<Html<String>> {
    render("index.html", BOT_NAME_PLACEHOLDER, bot_name)
}

pub fn render_activity(client_id: &str) -> anyhow::Result<Html<String>> {
    render("activity.html", CLIENT_ID_PLACEHOLDER, client_id)
}

pub async fn static_file(Path(path): Path<String>) -> Result<impl IntoResponse, StatusCode> {
    if path.ends_with(".html") {
        return Err(StatusCode::NOT_FOUND);
    }
    serve(&path)
}
