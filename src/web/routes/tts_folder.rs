use crate::audio::dj::tts::list_missing_files;
use crate::bucket::with_trailing_slash;
use crate::state::Data;
use crate::web::error::ApiError;
use crate::web::routes::files::is_plain_path;
use axum::Json as AxumJson;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct TtsFolderParams {
    pub folder: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TtsFolderCheck {
    pub folder: String,
    pub missing_files: Vec<String>,
}

pub async fn check_tts_folder(
    State(bot_state): State<Data>,
    Path(encoding): Path<String>,
    Query(params): Query<TtsFolderParams>,
) -> Result<AxumJson<TtsFolderCheck>, ApiError> {
    let encoder = bot_state
        .tts_encodings
        .encoder(&encoding)
        .map_err(|e| ApiError::not_found(format!("{e:#}")))?;
    let folder = with_trailing_slash(
        &params
            .folder
            .unwrap_or_else(|| bot_state.tts_encodings.audio_folder(&encoding)),
    );
    let location = folder.strip_prefix("s3://").unwrap_or(&folder);
    if !is_plain_path(location) {
        return Err(ApiError::bad_request(format!(
            "Invalid {encoding} audio folder {folder:?}"
        )));
    }
    let missing_files = list_missing_files(&bot_state.file_resolver, &*encoder, &folder)
        .await
        .map_err(ApiError::object_store)?;
    Ok(AxumJson(TtsFolderCheck {
        folder,
        missing_files,
    }))
}
