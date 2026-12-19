use crate::audio::dj::tts::{TtsEncodingDef, list_missing_files};
use crate::bucket::is_plain_path;
use crate::state::Data;
use crate::web::error::ApiError;
use axum::Json as AxumJson;
use axum::extract::State;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct TtsFolderCheck {
    pub folder: String,
    pub missing_files: Vec<String>,
    pub invalid_files: Vec<String>,
}

pub async fn validate_tts_encoding(
    State(bot_state): State<Data>,
    AxumJson(definition): AxumJson<TtsEncodingDef>,
) -> Result<AxumJson<TtsFolderCheck>, ApiError> {
    let folder = bot_state.tts_encodings.definition_folder(&definition);
    let location = folder.strip_prefix("s3://").unwrap_or(&folder);
    if !is_plain_path(location) {
        return Err(ApiError::bad_request(format!(
            "Invalid audio folder {folder:?}"
        )));
    }
    let (missing_files, invalid_files) =
        list_missing_files(&bot_state.file_resolver, &definition, &folder)
            .await
            .map_err(ApiError::object_store)?;
    Ok(AxumJson(TtsFolderCheck {
        folder,
        missing_files,
        invalid_files,
    }))
}
