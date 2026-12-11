use crate::audio::dj::config::{
    ConfiguredPlaylist, DJConfig, LoadedConfig, Order, Playlist, PlaylistEntry, SegmentDefaults,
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

pub struct DJConfigRegistry {
    pub configs: JsonRegistry<DJConfig>,
    pub playlists: JsonRegistry<Playlist>,
    pub schedules: JsonRegistry<Schedule>,
    loaded: Mutex<HashMap<String, watch::Sender<Arc<LoadedConfig>>>>,
    loaded_schedules: Mutex<HashMap<String, watch::Sender<Arc<Schedule>>>>,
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
            loaded: Mutex::default(),
            loaded_schedules: Mutex::default(),
        }));
        for name in registry.configs.list() {
            registry.publish(&name);
        }
        registry.spawn_publisher();
        registry
    }

    pub fn subscribe(&self, name: &str) -> anyhow::Result<watch::Receiver<Arc<LoadedConfig>>> {
        let mut loaded = self.loaded.lock().unwrap();
        if let Some(sender) = loaded.get(name) {
            return Ok(sender.subscribe());
        }
        let config = Arc::new(self.load(name)?);
        Ok(loaded
            .entry(name.to_string())
            .or_insert_with(|| watch::channel(config).0)
            .subscribe())
    }

    pub fn subscribe_schedule(&self, name: &str) -> anyhow::Result<watch::Receiver<Arc<Schedule>>> {
        let mut loaded = self.loaded_schedules.lock().unwrap();
        if let Some(sender) = loaded.get(name) {
            return Ok(sender.subscribe());
        }
        let schedule = self.schedules.require(name)?;
        Ok(loaded
            .entry(name.to_string())
            .or_insert_with(|| watch::channel(schedule).0)
            .subscribe())
    }

    fn publish_schedule(&self, name: &str) {
        let Some(schedule) = self.schedules.get(name) else {
            return;
        };
        match self
            .loaded_schedules
            .lock()
            .unwrap()
            .entry(name.to_string())
        {
            Entry::Occupied(sender) => {
                sender.get().send_replace(schedule);
            }
            Entry::Vacant(slot) => {
                slot.insert(watch::channel(schedule).0);
            }
        }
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
        let mut loaded = self.loaded.lock().unwrap();
        let config = match self.load(name) {
            Ok(config) => Arc::new(config),
            Err(e) => {
                tracing::warn!("Keeping the last loaded copy of DJ config {name:?}: {e:#}");
                return;
            }
        };
        match loaded.entry(name.to_string()) {
            Entry::Occupied(sender) => {
                sender.get().send_replace(config);
            }
            Entry::Vacant(slot) => {
                slot.insert(watch::channel(config).0);
            }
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
        let uses_folder = |defaults: &SegmentDefaults| {
            defaults.tts_config.as_ref().is_some_and(|tts| {
                tts.audio_folders
                    .values()
                    .filter_map(|folder| folder.strip_prefix("s3://"))
                    .any(|folder| key.starts_with(folder))
            })
        };

        let playlists = self.playlists.list().into_iter().filter_map(|name| {
            let playlist = self.playlists.get(&name)?;
            let references = uses_folder(&playlist.segment_defaults)
                || playlist.entries.iter().any(|entry| match entry {
                    PlaylistEntry::Track(track) => {
                        track.filename.strip_prefix("s3://") == Some(key)
                    }
                    PlaylistEntry::Tts(tts) => tts
                        .audio_folder
                        .as_deref()
                        .and_then(|folder| folder.strip_prefix("s3://"))
                        .is_some_and(|folder| key.starts_with(folder)),
                    PlaylistEntry::Noise(_) => false,
                });
            references.then_some(FileReference {
                kind: "playlist",
                name,
            })
        });
        let configs = self.configs.list().into_iter().filter_map(|name| {
            let config = self.configs.get(&name)?;
            config
                .playlists
                .values()
                .any(|playlist| uses_folder(&playlist.segment_defaults))
                .then_some(FileReference {
                    kind: "DJ config",
                    name,
                })
        });

        let mut references: Vec<_> = playlists.chain(configs).collect();
        references.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        references
    }
}
