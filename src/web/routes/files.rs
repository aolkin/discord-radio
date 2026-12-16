use crate::audio::SAMPLE_RATE;
use crate::audio::codec::convert::convert_upload;
use crate::audio::dj::tts::TTS_ROOT;
use crate::bucket::cache::ObjectInfo;
use crate::bucket::is_plain_path;
use crate::bucket::registry::is_valid_name;
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus};
use anyhow::Context;
use axum::Json as AxumJson;
use axum::extract::multipart::MultipartError;
use axum::extract::{Multipart, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWriteExt};

const TRACKS_ROOT: &str = "tracks/";
const IMAGE_ROOT: &str = "images/";
const THUMBNAIL_URL_EXPIRY: Duration = Duration::from_secs(15 * 60);
pub const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;

/// The root that `prefix` sits under, if `prefix` is a valid folder to upload
/// into or create folders in.
fn upload_root(prefix: &str) -> Option<&'static str> {
    let root = [TRACKS_ROOT, TTS_ROOT, IMAGE_ROOT]
        .into_iter()
        .find(|root| prefix.starts_with(root))?;
    (prefix.ends_with('/') && is_plain_path(prefix)).then_some(root)
}

fn invalid_prefix(prefix: &str) -> ApiError {
    ApiError::bad_request(format!(
        "Invalid prefix {prefix:?}; it must be a folder under {TRACKS_ROOT}, {TTS_ROOT} or {IMAGE_ROOT}"
    ))
}

#[derive(Debug, Deserialize)]
pub struct BrowseFilesParams {
    pub prefix: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BrowseFilesResponse {
    pub prefix: String,
    pub folders: Vec<String>,
    pub files: Vec<BrowsedFile>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BrowsedFile {
    #[serde(flatten)]
    pub info: ObjectInfo,
    pub url: Option<String>,
}

pub async fn browse_files(
    State(bot_state): State<Data>,
    Query(params): Query<BrowseFilesParams>,
) -> Result<AxumJson<BrowseFilesResponse>, ApiError> {
    let backend = bot_state
        .file_resolver
        .backend()
        .map_err(ApiError::object_store)?;
    let listing = backend
        .list_dir(&params.prefix)
        .await
        .map_err(ApiError::object_store)?;
    let mut files = Vec::with_capacity(listing.files.len());
    for info in listing.files {
        let url = if info.key.starts_with(IMAGE_ROOT) {
            Some(
                backend
                    .presign_get(&info.key, THUMBNAIL_URL_EXPIRY)
                    .await
                    .map_err(ApiError::object_store)?,
            )
        } else {
            None
        };
        files.push(BrowsedFile { info, url });
    }
    Ok(AxumJson(BrowseFilesResponse {
        prefix: params.prefix,
        folders: listing.folders,
        files,
    }))
}

#[derive(Debug, Serialize)]
pub struct FileKeyResponse {
    pub key: String,
}

pub async fn upload_file(
    State(bot_state): State<Data>,
    Query(params): Query<BrowseFilesParams>,
    mut multipart: Multipart,
) -> Result<AxumJson<FileKeyResponse>, ApiError> {
    let root = upload_root(&params.prefix).ok_or_else(|| invalid_prefix(&params.prefix))?;

    let multipart_error = |e: MultipartError| ApiError::new(e.status(), e);
    let (filename, spool) = loop {
        let mut field = multipart
            .next_field()
            .await
            .map_err(multipart_error)?
            .ok_or_else(|| ApiError::bad_request("Missing \"file\" field"))?;
        if field.name() == Some("file") {
            let filename = field.file_name().map(str::to_string);
            let spool = tempfile::NamedTempFile::new().context("Creating the upload spool file")?;
            let mut writer =
                tokio::fs::File::from_std(spool.reopen().context("Opening the spool file")?);
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                writer
                    .write_all(&chunk)
                    .await
                    .context("Writing the spool file")?;
            }
            writer.flush().await.context("Writing the spool file")?;
            break (filename, spool);
        }
    };

    let filename = filename
        .filter(|name| !name.is_empty() && !name.contains(['/', '\\']) && name != "..")
        .ok_or_else(|| ApiError::bad_request("The file needs a plain filename"))?;
    let extension = filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let file = tokio::fs::File::from_std(spool.reopen().context("Opening the spool file")?);
    let (filename, mut body, content_type): (_, Box<dyn AsyncRead + Send + Unpin>, _) = if root
        != IMAGE_ROOT
    {
        let (extension, content_type) = match extension.as_str() {
            "mp3" => ("mp3", "audio/mpeg"),
            "ogg" => ("ogg", "audio/ogg"),
            "wav" => ("wav", "audio/wav"),
            _ => {
                return Err(ApiError::bad_request(
                    "Only .mp3, .ogg and .wav files are accepted",
                ));
            }
        };
        let check_file = spool.reopen().context("Opening the spool file")?;
        let converted =
            tokio::task::spawn_blocking(move || convert_upload(check_file, extension, SAMPLE_RATE))
                .await
                .context("Sample rate conversion failed to run")?
                .status(StatusCode::UNPROCESSABLE_ENTITY)?;
        match converted {
            Some(ogg) => {
                let stem = filename
                    .rsplit_once('.')
                    .map_or(&*filename, |(stem, _)| stem);
                (
                    format!("{stem}.ogg"),
                    Box::new(std::io::Cursor::new(ogg)),
                    "audio/ogg",
                )
            }
            None => (filename, Box::new(file), content_type),
        }
    } else {
        let content_type = match extension.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            _ => {
                return Err(ApiError::bad_request(
                    "Only .png, .jpg and .gif files are accepted",
                ));
            }
        };
        (filename, Box::new(file), content_type)
    };

    let key = format!("{}{filename}", params.prefix);
    bot_state
        .file_resolver
        .bucket()
        .map_err(ApiError::object_store)?
        .upload(&key, &mut body, content_type)
        .await
        .map_err(ApiError::object_store)?;
    Ok(AxumJson(FileKeyResponse { key }))
}

#[derive(Debug, Deserialize)]
pub struct DeleteFileParams {
    pub key: String,
}

pub async fn delete_file(
    State(bot_state): State<Data>,
    Query(params): Query<DeleteFileParams>,
) -> Result<StatusCode, ApiError> {
    let key = params.key;
    if key.ends_with('/') {
        return Err(ApiError::bad_request(format!(
            "Invalid key {key:?}; folders are deleted with the folder route"
        )));
    }
    let in_root = upload_root(&format!("{key}/")).is_some_and(|root| key.len() > root.len());
    if !in_root {
        return Err(ApiError::bad_request(format!(
            "Invalid key {key:?}; it must be a file under {TRACKS_ROOT}, {TTS_ROOT} or {IMAGE_ROOT}"
        )));
    }

    let mut references = bot_state.dj_config_manager.files_referencing(&key);
    references.extend(bot_state.tts_encodings.files_referencing(&key));
    if !references.is_empty() {
        let names = references
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ApiError::conflict(format!(
            "{key} is still used by: {names}"
        )));
    }

    bot_state
        .file_resolver
        .bucket()
        .map_err(ApiError::object_store)?
        .delete(&key)
        .await
        .map_err(ApiError::object_store)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct CreateFolderRequest {
    pub prefix: String,
    pub name: String,
}

pub async fn create_folder(
    State(bot_state): State<Data>,
    AxumJson(request): AxumJson<CreateFolderRequest>,
) -> Result<AxumJson<FileKeyResponse>, ApiError> {
    if upload_root(&request.prefix).is_none() {
        return Err(invalid_prefix(&request.prefix));
    }
    if !is_valid_name(&request.name) {
        return Err(ApiError::bad_request(
            "Folder names may contain only letters, digits, - and _",
        ));
    }

    let key = format!("{}{}/", request.prefix, request.name);
    bot_state
        .file_resolver
        .bucket()
        .map_err(ApiError::object_store)?
        .upload_bytes(&key, &[], "application/x-directory")
        .await
        .map_err(ApiError::object_store)?;
    Ok(AxumJson(FileKeyResponse { key }))
}

#[derive(Debug, Deserialize)]
pub struct DeleteFolderParams {
    pub prefix: String,
}

pub async fn delete_folder(
    State(bot_state): State<Data>,
    Query(params): Query<DeleteFolderParams>,
) -> Result<StatusCode, ApiError> {
    let prefix = params.prefix;
    let in_root = upload_root(&prefix).is_some_and(|root| prefix.len() > root.len());
    if !in_root {
        return Err(invalid_prefix(&prefix));
    }

    bot_state
        .file_resolver
        .backend()
        .map_err(ApiError::object_store)?
        .delete_dir(&prefix)
        .await
        .map_err(ApiError::object_store)?;
    Ok(StatusCode::NO_CONTENT)
}
