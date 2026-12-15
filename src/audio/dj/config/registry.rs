use crate::audio::dj::config::{
    ConfiguredPlaylist, DJConfig, LoadedConfig, Order, Playlist, PlaylistEntry,
};
use crate::audio::dj::manager::DEFAULT_DJ_CONFIG;
use crate::audio::dj::schedule::Schedule;
use crate::audio::dj::weighted_choice::Weighted;
use crate::bucket::FileResolver;
use crate::bucket::registry::JsonRegistry;
use anyhow::Context;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

pub struct WatchedMap<T>(Mutex<HashMap<String, watch::Sender<Arc<T>>>>);

impl<T> Default for WatchedMap<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> WatchedMap<T> {
    pub fn subscribe(
        &self,
        name: &str,
        load: impl FnOnce() -> anyhow::Result<Arc<T>>,
    ) -> anyhow::Result<watch::Receiver<Arc<T>>> {
        let mut senders = self.0.lock().unwrap();
        if let Some(sender) = senders.get(name) {
            return Ok(sender.subscribe());
        }
        let value = load()?;
        Ok(senders
            .entry(name.to_string())
            .or_insert_with(|| watch::channel(value).0)
            .subscribe())
    }

    pub fn publish(
        &self,
        name: &str,
        load: impl FnOnce() -> anyhow::Result<Arc<T>>,
    ) -> anyhow::Result<()> {
        let mut senders = self.0.lock().unwrap();
        let value = load()?;
        match senders.entry(name.to_string()) {
            Entry::Occupied(sender) => {
                sender.get().send_replace(value);
            }
            Entry::Vacant(slot) => {
                slot.insert(watch::channel(value).0);
            }
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) {
        self.0.lock().unwrap().remove(name);
    }
}

pub struct DJConfigRegistry {
    pub configs: JsonRegistry<DJConfig>,
    pub playlists: JsonRegistry<Playlist>,
    pub schedules: JsonRegistry<Schedule>,
    loaded: WatchedMap<LoadedConfig>,
    loaded_schedules: WatchedMap<Schedule>,
}

impl DJConfigRegistry {
    pub async fn from_storage(
        configs_path: String,
        playlists_path: String,
        schedules_path: String,
        file_resolver: FileResolver,
    ) -> &'static Self {
        let registry: &'static Self = Box::leak(Box::new(Self {
            configs: JsonRegistry::from_storage(configs_path, file_resolver.clone()).await,
            playlists: JsonRegistry::from_storage(playlists_path, file_resolver.clone()).await,
            schedules: JsonRegistry::from_storage(schedules_path, file_resolver).await,
            loaded: WatchedMap::default(),
            loaded_schedules: WatchedMap::default(),
        }));
        for name in registry.configs.list() {
            registry.publish(&name);
        }
        registry.spawn_publisher();
        registry
    }

    pub fn subscribe(&self, name: &str) -> anyhow::Result<watch::Receiver<Arc<LoadedConfig>>> {
        self.loaded
            .subscribe(name, || self.load(name).map(Arc::new))
    }

    pub fn subscribe_schedule(&self, name: &str) -> anyhow::Result<watch::Receiver<Arc<Schedule>>> {
        self.loaded_schedules
            .subscribe(name, || self.schedules.require(name))
    }

    fn spawn_publisher(&'static self) {
        let mut configs = self.configs.subscribe();
        let mut playlists = self.playlists.subscribe();
        let mut schedules = self.schedules.subscribe();
        tokio::spawn(async move {
            loop {
                let changed = tokio::select! {
                    name = configs.recv() => name.map(|name| self.publish(&name)),
                    name = playlists.recv() => name.map(|name| self.publish_playlist(&name)),
                    name = schedules.recv() => name.map(|name| self.publish_schedule(&name)),
                };
                match changed {
                    Ok(()) => {}
                    Err(RecvError::Lagged(_)) => {
                        for name in self.configs.list() {
                            self.publish(&name);
                        }
                        for name in self.schedules.list() {
                            self.publish_schedule(&name);
                        }
                    }
                    Err(RecvError::Closed) => return,
                }
            }
        });
    }

    fn publish(&self, name: &str) {
        if let Err(e) = self.loaded.publish(name, || self.load(name).map(Arc::new)) {
            tracing::warn!("Keeping the last loaded copy of DJ config {name:?}: {e:#}");
        }
    }

    fn publish_schedule(&self, name: &str) {
        if self.schedules.get(name).is_none() {
            self.loaded_schedules.remove(name);
            return;
        }
        if let Err(e) = self
            .loaded_schedules
            .publish(name, || self.schedules.require(name))
        {
            tracing::warn!("Keeping the last loaded copy of schedule {name:?}: {e:#}");
        }
    }

    fn publish_playlist(&self, playlist: &str) {
        for name in self.configs.list() {
            if self
                .configs
                .get(&name)
                .is_some_and(|config| config.playlists.contains_key(playlist))
            {
                self.publish(&name);
            }
        }
    }

    fn load(&self, name: &str) -> anyhow::Result<LoadedConfig> {
        let config = match self.configs.get(name) {
            Some(config) => config,
            None if name == DEFAULT_DJ_CONFIG => Arc::new(DJConfig {
                name: name.to_string(),
                ..DJConfig::default()
            }),
            None => anyhow::bail!("no DJ config {name:?}"),
        };
        let playlists = config
            .playlists
            .iter()
            .map(|(playlist_name, playlist_config)| {
                let file = self.playlists.require(playlist_name)?;
                if playlist_config.order == Order::Weighted
                    && file.entries.iter().all(|entry| entry.weight() == 0)
                {
                    anyhow::bail!("playlist {playlist_name:?} has no entry with weight above 0");
                }
                Ok(ConfiguredPlaylist {
                    weight: playlist_config.weight.get(),
                    playback: playlist_config.playback,
                    order: playlist_config.order,
                    segment_defaults: playlist_config.segment_defaults.or(&file.segment_defaults),
                    file,
                })
            })
            .collect::<anyhow::Result<_>>()
            .with_context(|| format!("DJ config {name:?}"))?;
        Ok(LoadedConfig { config, playlists })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct FileReference {
    pub kind: &'static str,
    pub name: String,
}

impl std::fmt::Display for FileReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {:?}", self.kind, self.name)
    }
}

impl DJConfigRegistry {
    pub fn files_referencing(&self, key: &str) -> Vec<FileReference> {
        let mut references: Vec<_> = self
            .playlists
            .list()
            .into_iter()
            .filter_map(|name| {
                let playlist = self.playlists.get(&name)?;
                playlist
                    .entries
                    .iter()
                    .any(|entry| match entry {
                        PlaylistEntry::Track(track) => {
                            track.filename.strip_prefix("s3://") == Some(key)
                        }
                        PlaylistEntry::Tts(_) | PlaylistEntry::Noise(_) => false,
                    })
                    .then_some(FileReference {
                        kind: "playlist",
                        name,
                    })
            })
            .collect();
        references.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        references
    }
}
