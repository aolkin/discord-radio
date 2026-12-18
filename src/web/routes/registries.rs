use crate::audio::dj::config::{DJConfig, Playlist};
use crate::audio::dj::tts::TtsEncodingDef;
use crate::audio::presets::SignalParameters;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, RegistryError};
use crate::state::Data;
use crate::web::error::{ApiError, WithStatus};
use axum::Json as AxumJson;
use axum::Router;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::get;
use serde::Deserialize;
use std::sync::Arc;

pub trait RoutedEntry: RegistryEntry + Send + Sync + 'static {
    const PATH: &'static str;
    const FLAG_DEFAULTS: bool = false;

    fn registry(bot_state: Data) -> &'static JsonRegistry<Self>;

    fn validate_body(
        _bot_state: &Data,
        _body: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), ApiError> {
        Ok(())
    }
}

impl RoutedEntry for SignalParameters {
    const PATH: &'static str = "/api/signal-presets";
    const FLAG_DEFAULTS: bool = true;

    fn registry(bot_state: Data) -> &'static JsonRegistry<Self> {
        &bot_state.preset_manager
    }
}

impl RoutedEntry for DJConfig {
    const PATH: &'static str = "/api/dj-configs";

    fn registry(bot_state: Data) -> &'static JsonRegistry<Self> {
        &bot_state.dj_config_manager.configs
    }

    fn validate_body(
        bot_state: &Data,
        body: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), ApiError> {
        if let Some(playlists) = body
            .get("playlists")
            .and_then(|playlists| playlists.as_object())
        {
            for playlist in playlists.keys() {
                bot_state
                    .dj_config_manager
                    .playlists
                    .require(playlist)
                    .status(StatusCode::UNPROCESSABLE_ENTITY)?;
            }
        }
        Ok(())
    }
}

impl RoutedEntry for Playlist {
    const PATH: &'static str = "/api/playlists";

    fn registry(bot_state: Data) -> &'static JsonRegistry<Self> {
        &bot_state.dj_config_manager.playlists
    }
}

impl RoutedEntry for TtsEncodingDef {
    const PATH: &'static str = "/api/tts-encodings";
    const FLAG_DEFAULTS: bool = true;

    fn registry(bot_state: Data) -> &'static JsonRegistry<Self> {
        &bot_state.tts_encodings.registry
    }
}

pub struct Registry<T: RoutedEntry>(pub &'static JsonRegistry<T>);

impl<T: RoutedEntry> FromRequestParts<Data> for Registry<T> {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(_: &mut Parts, bot_state: &Data) -> Result<Self, Self::Rejection> {
        Ok(Self(T::registry(bot_state)))
    }
}

#[derive(Debug, Deserialize)]
pub struct RefreshParams {
    #[serde(default)]
    pub refresh: bool,
}

pub async fn list<T: RoutedEntry>(Registry(registry): Registry<T>) -> AxumJson<serde_json::Value> {
    let names = registry.list();
    AxumJson(if T::FLAG_DEFAULTS {
        names
            .into_iter()
            .map(|name| serde_json::json!({ "default": registry.is_default(&name), "name": name }))
            .collect()
    } else {
        names.into()
    })
}

pub async fn reload<T: RoutedEntry>(Registry(registry): Registry<T>) -> StatusCode {
    registry.reload().await;
    StatusCode::OK
}

pub async fn get_entry<T: RoutedEntry>(
    Registry(registry): Registry<T>,
    Path(name): Path<String>,
    Query(params): Query<RefreshParams>,
) -> Result<AxumJson<Arc<T>>, ApiError> {
    if params.refresh {
        return registry
            .refresh(&name)
            .await
            .map(AxumJson)
            .map_err(registry_error);
    }
    registry
        .get(&name)
        .map(AxumJson)
        .ok_or_else(|| ApiError::not_found(format!("No {} {name:?}", T::KIND)))
}

pub async fn put<T: RoutedEntry>(
    State(bot_state): State<Data>,
    Registry(registry): Registry<T>,
    Path(name): Path<String>,
    AxumJson(body): AxumJson<serde_json::Map<String, serde_json::Value>>,
) -> Result<StatusCode, ApiError> {
    T::validate_body(&bot_state, &body)?;
    registry.save(&name, body).await.map_err(registry_error)?;
    Ok(StatusCode::OK)
}

pub async fn post<T: RoutedEntry>(
    State(bot_state): State<Data>,
    Registry(registry): Registry<T>,
    Path(name): Path<String>,
    AxumJson(body): AxumJson<serde_json::Map<String, serde_json::Value>>,
) -> Result<StatusCode, ApiError> {
    if registry.get(&name).is_some() {
        return Err(ApiError::conflict(format!(
            "A {} named {name:?} already exists",
            T::KIND
        )));
    }
    put::<T>(
        State(bot_state),
        Registry(registry),
        Path(name),
        AxumJson(body),
    )
    .await
}

pub fn routes<T: RoutedEntry>() -> Router<Data> {
    Router::new()
        .route(T::PATH, get(list::<T>).post(reload::<T>))
        .route(
            &format!("{}/{{name}}", T::PATH),
            get(get_entry::<T>).put(put::<T>).post(post::<T>),
        )
}

fn registry_error(e: RegistryError) -> ApiError {
    match e {
        RegistryError::InvalidName => ApiError::new(StatusCode::BAD_REQUEST, e),
        RegistryError::Invalid(e) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, e),
        RegistryError::Storage(e) => ApiError::object_store(e),
        RegistryError::Parse(e) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e),
        RegistryError::Default => ApiError::conflict(e.to_string()),
    }
}
