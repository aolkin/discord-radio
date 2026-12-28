use crate::bucket::FileResolver;
use anyhow::{Context, anyhow, bail};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

const CHANGE_CAPACITY: usize = 64;

/// A JSON document stored by name in a [`JsonRegistry`]. Its `name` field
/// holds the name it is stored under.
pub trait RegistryEntry: Serialize + DeserializeOwned + garde::Validate<Context = ()> {
    const KIND: &'static str;
    const DEFAULTS: &'static [&'static str] = &[];
    const RESERVED: &'static [&'static str] = &[];

    fn name(&self) -> &str;
}

macro_rules! registry_entry {
    (
        $type:ty, $kind:literal
        $(, defaults = [$($default:expr),* $(,)?])?
        $(, reserved = [$($reserved:expr),* $(,)?])?
        $(,)?
    ) => {
        impl $crate::bucket::registry::RegistryEntry for $type {
            const KIND: &'static str = $kind;
            $(const DEFAULTS: &'static [&'static str] = &[$($default),*];)?
            $(const RESERVED: &'static [&'static str] = &[$($reserved),*];)?

            fn name(&self) -> &str {
                &self.name
            }
        }
    };
}

pub(crate) use registry_entry;

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("names may only contain letters, digits, '-' and '_'")]
    InvalidName,
    #[error(transparent)]
    Invalid(anyhow::Error),
    #[error(transparent)]
    Storage(#[from] anyhow::Error),
    #[error(transparent)]
    Parse(anyhow::Error),
    #[error("default entries cannot be overwritten; use Save as")]
    Default,
}

pub struct JsonRegistry<T> {
    entries: RwLock<HashMap<String, Arc<T>>>,
    defaults: HashSet<String>,
    changes: broadcast::Sender<String>,
    path: &'static str,
    file_resolver: FileResolver,
}

impl<T: RegistryEntry> JsonRegistry<T> {
    /// Loads the built-in defaults, then every entry under `path` locally and
    /// in object storage. An entry in object storage replaces a local entry of
    /// the same name. A stored entry named like a default is skipped.
    pub async fn from_storage(path: &'static str, file_resolver: FileResolver) -> Self {
        let mut entries = HashMap::new();
        let mut defaults: HashSet<String> = T::RESERVED.iter().map(ToString::to_string).collect();
        for json in T::DEFAULTS {
            let entry: T = serde_json::from_str(json).expect("a default entry parses");
            garde::Validate::validate(&entry).expect("a default entry is valid");
            defaults.insert(entry.name().to_string());
            entries.insert(entry.name().to_string(), Arc::new(entry));
        }

        entries.extend(Self::load_stored(&path, &file_resolver, &defaults).await);

        if entries.is_empty() {
            tracing::warn!("No {}s loaded", T::KIND);
        } else {
            tracing::info!("Loaded {} {}s", entries.len(), T::KIND);
        }

        Self {
            entries: RwLock::new(entries),
            defaults,
            changes: broadcast::channel(CHANGE_CAPACITY).0,
            path,
            file_resolver,
        }
    }

    async fn load_stored(
        path: &str,
        file_resolver: &FileResolver,
        defaults: &HashSet<String>,
    ) -> HashMap<String, Arc<T>> {
        let mut entries = HashMap::new();
        let filenames = file_resolver.list(path).await;
        for filename in filenames.iter().filter(|f| f.ends_with(".json")) {
            let name = file_name_stem(filename);
            let parsed = if defaults.contains(name) {
                Err(anyhow!("a default {} has this name", T::KIND))
            } else {
                file_resolver
                    .resolve_contents(filename)
                    .await
                    .and_then(|bytes| parse::<T>(&bytes, name))
            };
            match parsed {
                Ok(entry) => {
                    tracing::info!("Loaded {} {name} from {filename}", T::KIND);
                    entries.insert(name.to_string(), Arc::new(entry));
                }
                Err(e) => tracing::warn!("Failed to load {} from {filename}: {e:#}", T::KIND),
            }
        }
        entries
    }

    pub async fn reload(&self) {
        let loaded = Self::load_stored(&self.path, &self.file_resolver, &self.defaults).await;
        for (name, entry) in loaded {
            self.publish(&name, entry);
        }
    }

    fn key(&self, name: &str) -> String {
        format!("{}{name}.json", self.path)
    }

    fn remote_key(&self, name: &str) -> Result<String, RegistryError> {
        if !is_valid_name(name) {
            return Err(RegistryError::InvalidName);
        }
        Ok(self.key(name))
    }

    pub fn get(&self, name: &str) -> Option<Arc<T>> {
        self.entries.read().unwrap().get(name).cloned()
    }

    pub fn require(&self, name: &str) -> anyhow::Result<Arc<T>> {
        self.get(name).with_context(|| {
            format!(
                "{} {name:?} ({}) is missing or invalid",
                T::KIND,
                self.key(name)
            )
        })
    }

    pub fn list(&self) -> Vec<String> {
        self.entries.read().unwrap().keys().cloned().collect()
    }

    pub fn is_default(&self, name: &str) -> bool {
        self.defaults.contains(name)
    }

    /// Writes `body` to object storage as the entry named `name`, replacing
    /// any entry of the same name. Defaults are rejected.
    pub async fn save(
        &self,
        name: &str,
        mut body: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), RegistryError> {
        if self.is_default(name) {
            return Err(RegistryError::Default);
        }
        let key = self.remote_key(name)?;
        body.entry("name").or_insert_with(|| name.into());
        let entry: T =
            serde_json::from_value(body.into()).map_err(|e| RegistryError::Invalid(e.into()))?;
        ensure_name(&entry, name).map_err(RegistryError::Invalid)?;
        garde::Validate::validate(&entry)
            .map_err(garde_error)
            .map_err(RegistryError::Invalid)?;
        let bytes = serde_json::to_vec_pretty(&entry).expect("a registry entry always serializes");
        self.file_resolver
            .bucket()?
            .upload_bytes(&key, &bytes, "application/json")
            .await?;

        self.publish(name, Arc::new(entry));
        Ok(())
    }

    /// Re-fetches the entry named `name` from object storage and replaces the
    /// in-memory copy with it. A default is returned without fetching.
    pub async fn refresh(&self, name: &str) -> Result<Arc<T>, RegistryError> {
        if let Some(entry) = self.get(name).filter(|_| self.is_default(name)) {
            return Ok(entry);
        }
        let key = self.remote_key(name)?;
        let bytes = self.file_resolver.backend()?.download_bytes(&key).await?;
        let entry = Arc::new(parse::<T>(&bytes, name).map_err(RegistryError::Parse)?);
        self.publish(name, entry.clone());
        Ok(entry)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.changes.subscribe()
    }

    fn publish(&self, name: &str, entry: Arc<T>) {
        self.entries
            .write()
            .unwrap()
            .insert(name.to_string(), entry);
        self.changes.send(name.to_string()).ok();
    }
}

fn parse<T: RegistryEntry>(bytes: &[u8], name: &str) -> anyhow::Result<T> {
    let entry: T = serde_json::from_slice(bytes).context("parsing JSON")?;
    ensure_name(&entry, name)?;
    garde::Validate::validate(&entry).map_err(garde_error)?;
    Ok(entry)
}

pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ensure_name<T: RegistryEntry>(entry: &T, name: &str) -> anyhow::Result<()> {
    if entry.name() != name {
        bail!(
            "stored name {:?} does not match file name {name:?}",
            entry.name()
        );
    }
    Ok(())
}

fn file_name_stem(filename: &str) -> &str {
    let file_name = filename.rsplit('/').next().unwrap_or(filename);
    file_name.strip_suffix(".json").unwrap_or(file_name)
}

pub fn garde_error(report: garde::Report) -> anyhow::Error {
    anyhow!(report.to_string().trim_end().to_owned())
}
