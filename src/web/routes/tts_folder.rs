use crate::audio::dj::tts::list_missing_files;
use crate::bucket::{is_plain_path, with_trailing_slash};
use crate::state::Data;
use crate::web::error::ApiError;
use axum::Json as AxumJson;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Deserialize)]
pub struct TtsFolderParams {
    pub folder: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TtsFolderCheck {
    pub folder: String,
    pub missing_files: Vec<String>,
    pub invalid_files: Vec<String>,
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
    let (missing_files, invalid_files) =
        list_missing_files(&bot_state.file_resolver, &*encoder, &folder)
            .await
            .map_err(ApiError::object_store)?;
    Ok(AxumJson(TtsFolderCheck {
        folder,
        missing_files,
        invalid_files,
    }))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TtsAudioRoot {
    pub folder: String,
}

pub async fn get_tts_audio_root(State(bot_state): State<Data>) -> AxumJson<TtsAudioRoot> {
    AxumJson(TtsAudioRoot {
        folder: bot_state.tts_encodings.audio_root().to_owned(),
    })
}

#[derive(Debug, Deserialize)]
pub struct TtsAudioCheckRequest {
    pub folder: String,
    pub files: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TtsAudioCheck {
    pub missing_files: Vec<String>,
    pub invalid_files: Vec<String>,
}

pub async fn check_tts_audio_files(
    State(bot_state): State<Data>,
    AxumJson(request): AxumJson<TtsAudioCheckRequest>,
) -> Result<AxumJson<TtsAudioCheck>, ApiError> {
    let mut listings: HashMap<String, HashSet<String>> = HashMap::new();
    let mut missing_files = Vec::new();
    let mut invalid_files = Vec::new();
    for file in request.files {
        if !is_plain_path(&file) {
            invalid_files.push(file);
            continue;
        }
        let (dir, name) = file
            .rsplit_once('/')
            .map_or((String::new(), file.as_str()), |(dir, name)| {
                (format!("{dir}/"), name)
            });
        let folder = format!("{}{dir}", request.folder);
        if !listings.contains_key(&folder) {
            let listing = bot_state
                .file_resolver
                .list_files(&folder)
                .await
                .map_err(ApiError::object_store)?;
            listings.insert(folder.clone(), listing);
        }
        if !listings[&folder].contains(name) {
            missing_files.push(file);
        }
    }
    Ok(AxumJson(TtsAudioCheck {
        missing_files,
        invalid_files,
    }))
}
