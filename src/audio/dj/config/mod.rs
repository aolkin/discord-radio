use crate::audio::dj::announcement::Announcement;
use crate::audio::dj::segments::{
    CommonSegmentPlaybackConfig, NoiseEntry, NoiseSegment, Segment, TrackEntry, TrackSegment,
    TtsMessageDefaults, TtsMessageEntry, TtsSegment,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::audio::dj::tiered::TimedValue;
use crate::audio::dj::weighted_choice::{
    Entries, Identity, Weighted, WeightedPool, ambassador_impl_Weighted,
};
use crate::bucket::registry::{RegistryEntry, garde_error};
use crate::state::Data;
use ambassador::Delegate;
use field_trait::field_trait_impl;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use signal_presets::SignalPresets;
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub mod registry;
pub mod signal_presets;

#[derive(Deserialize, Serialize, Debug, Default, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct DJConfig {
    pub name: String,
    pub playlists: BTreeMap<String, PlaylistConfig>,
    #[garde(dive)]
    pub signal_presets: SignalPresets,
    #[garde(dive)]
    pub channel_statuses: ChannelStatuses,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Weighted,
    Sequential,
    Shuffle,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Playback {
    #[default]
    Single,
    All,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct PlaylistConfig {
    pub weight: NonZeroU32,
    #[serde(default)]
    pub playback: Playback,
    #[serde(default)]
    pub order: Order,
    #[serde(default)]
    pub segment_defaults: SegmentDefaults,
}

#[derive(Debug, Clone)]
pub struct ConfiguredPlaylist {
    pub weight: u32,
    pub playback: Playback,
    pub order: Order,
    pub segment_defaults: SegmentDefaults,
    pub file: Arc<Playlist>,
}

pub struct LoadedConfig {
    pub config: Arc<DJConfig>,
    pub playlists: Arc<[ConfiguredPlaylist]>,
}

#[field_trait_impl(WeightedPool<ChannelStatusEntry>)]
#[derive(Deserialize, Serialize, Debug, Default, garde::Validate)]
pub struct ChannelStatuses {
    #[garde(dive)]
    pub entries: Entries<ChannelStatusEntry>,
}

#[derive(Deserialize, Serialize, Debug, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct Playlist {
    pub name: String,
    #[serde(default)]
    #[garde(dive)]
    pub segment_defaults: SegmentDefaults,
    #[garde(dive)]
    pub entries: Entries<PlaylistEntry>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct SegmentDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(dive)]
    pub tts_config: Option<TtsMessageDefaults>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub announcements: Vec<AnnouncementEntry>,
}

static BUILT_IN_TTS_DEFAULTS: LazyLock<TtsMessageDefaults> = LazyLock::new(Default::default);

impl SegmentDefaults {
    pub fn tts_config(&self) -> &TtsMessageDefaults {
        self.tts_config.as_ref().unwrap_or(&BUILT_IN_TTS_DEFAULTS)
    }

    pub fn playback_config(&self, entry: EntryPlaybackConfig) -> CommonSegmentPlaybackConfig {
        CommonSegmentPlaybackConfig {
            signal_preset: entry
                .signal_preset
                .or_else(|| self.signal_preset.clone())
                .map(Into::into),
            channel_status: entry.channel_status.or_else(|| self.channel_status.clone()),
            announcement: entry.announcement.map(Announcement::new),
        }
    }

    pub fn or(&self, fallback: &Self) -> Self {
        Self {
            tts_config: self
                .tts_config
                .clone()
                .or_else(|| fallback.tts_config.clone()),
            signal_preset: self
                .signal_preset
                .clone()
                .or_else(|| fallback.signal_preset.clone()),
            channel_status: self
                .channel_status
                .clone()
                .or_else(|| fallback.channel_status.clone()),
            announcements: if self.announcements.is_empty() {
                fallback.announcements.clone()
            } else {
                self.announcements.clone()
            },
        }
    }
}

#[field_trait_impl]
impl Weighted for ConfiguredPlaylist {
    fn identity(&self) -> Identity {
        Identity::of(&self.file.name)
    }
}

impl RegistryEntry for Playlist {
    const KIND: &'static str = "playlist";

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

/// The kind is inferred from which fields are present.
#[derive(Deserialize, Serialize, Debug, Delegate, garde::Validate)]
#[serde(untagged)]
#[delegate(Weighted)]
pub enum PlaylistEntry {
    Track(#[garde(dive)] TrackEntry),
    Tts(#[garde(dive)] TtsMessageEntry),
    Noise(#[garde(dive)] NoiseEntry),
}

impl PlaylistEntry {
    pub fn announcement(&self) -> Option<&str> {
        let playback = match self {
            PlaylistEntry::Track(track) => &track.playback,
            PlaylistEntry::Tts(message) => &message.playback,
            PlaylistEntry::Noise(noise) => &noise.playback,
        };
        playback.announcement.as_deref()
    }

    pub async fn segment(
        &self,
        segment_defaults: &SegmentDefaults,
        announcement: Option<String>,
        bot_state: &Data,
    ) -> Box<dyn Segment> {
        match self {
            PlaylistEntry::Track(track) => {
                let mut track = track.clone();
                track.playback.announcement = track.playback.announcement.or(announcement);
                Box::new(
                    TrackSegment::from_entry(track, segment_defaults, &bot_state.duration_cache)
                        .await,
                )
            }
            PlaylistEntry::Tts(message) => {
                let mut message = message.clone();
                message.playback.announcement = message.playback.announcement.or(announcement);
                Box::new(TtsSegment::from_entry(message, segment_defaults, bot_state))
            }
            PlaylistEntry::Noise(noise) => {
                let mut noise = noise.clone();
                noise.playback.announcement = noise.playback.announcement.or(announcement);
                Box::new(NoiseSegment::from_entry(&noise, segment_defaults))
            }
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct ChannelStatusEntry {
    pub status: String,
    pub weight: u32,
    #[serde(flatten)]
    #[garde(dive)]
    pub duration: DurationRange,
}

#[field_trait_impl]
impl Weighted for ChannelStatusEntry {
    fn identity(&self) -> Identity {
        Identity::of((
            &self.status,
            self.duration.min_duration_seconds.to_bits(),
            self.duration.max_duration_seconds.to_bits(),
        ))
    }
}

impl Default for ChannelStatusEntry {
    fn default() -> Self {
        Self {
            status: String::new(),
            weight: 1,
            duration: DurationRange::default(),
        }
    }
}

impl From<&ChannelStatusEntry> for TimedValue<ChannelStatus> {
    fn from(entry: &ChannelStatusEntry) -> Self {
        TimedValue::temporary(
            ChannelStatus::Fixed(entry.status.clone()),
            entry.duration.sample(),
        )
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct AnnouncementEntry {
    pub message: String,
    pub weight: u32,
}

#[field_trait_impl]
impl Weighted for AnnouncementEntry {
    fn identity(&self) -> Identity {
        Identity::of(&self.message)
    }
}

impl Default for AnnouncementEntry {
    fn default() -> Self {
        Self {
            message: String::new(),
            weight: 1,
        }
    }
}

impl From<&AnnouncementEntry> for TimedValue<Option<Announcement>> {
    fn from(entry: &AnnouncementEntry) -> Self {
        TimedValue::permanent(
            (!entry.message.is_empty()).then(|| Announcement::new(entry.message.clone())),
        )
    }
}

impl RegistryEntry for DJConfig {
    const KIND: &'static str = "DJ config";

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct EntryPlaybackConfig {
    pub signal_preset: Option<String>,
    pub channel_status: Option<String>,
    pub announcement: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, garde::Validate)]
pub struct DurationRange {
    #[garde(range(min = 0.0, max = f32::MAX))]
    pub min_duration_seconds: f32,
    #[garde(range(min = self.min_duration_seconds, max = f32::MAX))]
    pub max_duration_seconds: f32,
}

impl DurationRange {
    pub fn sample(&self) -> Duration {
        let seconds = if self.min_duration_seconds >= self.max_duration_seconds {
            self.min_duration_seconds
        } else {
            rand::rng().random_range(self.min_duration_seconds..self.max_duration_seconds)
        };
        Duration::from_secs_f32(seconds)
    }
}

impl Default for DurationRange {
    fn default() -> Self {
        Self {
            min_duration_seconds: 60.0,
            max_duration_seconds: 120.0,
        }
    }
}
