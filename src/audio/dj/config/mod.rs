use crate::audio::dj::announcement::Announcement;
use crate::audio::dj::duration_from_secs;
use crate::audio::dj::segments::{
    CommonSegmentPlaybackConfig, NoiseEntry, NoiseSegment, Segment, TrackEntry, TrackSegment,
    TtsMessageDefaults, TtsMessageEntry, TtsSegment,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::audio::dj::tiered::TimedValue;
use crate::audio::dj::weighted_choice::{
    Entries, Identity, Weighted, WeightedPool, ambassador_impl_Weighted,
};
use crate::bucket::registry::registry_entry;
use crate::state::Data;
use ambassador::Delegate;
use field_trait::field_trait_impl;
use rand::RngExt;
use rand::seq::IndexedRandom;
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
    pub announcements: Vec<String>,
}

static BUILT_IN_TTS_DEFAULTS: LazyLock<TtsMessageDefaults> = LazyLock::new(Default::default);

impl SegmentDefaults {
    pub fn tts_config(&self) -> &TtsMessageDefaults {
        self.tts_config.as_ref().unwrap_or(&BUILT_IN_TTS_DEFAULTS)
    }

    pub fn pick_announcement(&self, own: Option<String>) -> Option<String> {
        own.or_else(|| self.announcements.choose(&mut rand::rng()).cloned())
    }

    pub fn playback_config(&self, entry: EntryPlaybackConfig) -> CommonSegmentPlaybackConfig {
        CommonSegmentPlaybackConfig {
            signal_preset: entry
                .signal_preset
                .or_else(|| self.signal_preset.clone())
                .map(Into::into),
            channel_status: entry.channel_status.or_else(|| self.channel_status.clone()),
            announcement: self
                .pick_announcement(entry.announcement)
                .map(Announcement::new),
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

registry_entry!(Playlist, "playlist");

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
    pub async fn segment(
        &self,
        segment_defaults: &SegmentDefaults,
        bot_state: &Data,
    ) -> anyhow::Result<Box<dyn Segment>> {
        Ok(match self {
            PlaylistEntry::Track(track) => Box::new(
                TrackSegment::from_entry(
                    track.clone(),
                    segment_defaults,
                    &bot_state.duration_cache,
                )
                .await?,
            ),
            PlaylistEntry::Tts(message) => Box::new(TtsSegment::from_entry(
                message.clone(),
                segment_defaults,
                bot_state,
            )),
            PlaylistEntry::Noise(noise) => {
                Box::new(NoiseSegment::from_entry(noise, segment_defaults)?)
            }
        })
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

impl TryFrom<&ChannelStatusEntry> for TimedValue<ChannelStatus> {
    type Error = anyhow::Error;

    fn try_from(entry: &ChannelStatusEntry) -> anyhow::Result<Self> {
        Ok(TimedValue::temporary(
            ChannelStatus::Fixed(entry.status.clone()),
            entry.duration.sample()?,
        ))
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

impl TryFrom<&AnnouncementEntry> for TimedValue<Option<Announcement>> {
    type Error = anyhow::Error;

    fn try_from(entry: &AnnouncementEntry) -> anyhow::Result<Self> {
        Ok(TimedValue::permanent(
            (!entry.message.is_empty()).then(|| Announcement::new(entry.message.clone())),
        ))
    }
}

registry_entry!(DJConfig, "DJ config");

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
    pub fn sample(&self) -> anyhow::Result<Duration> {
        let seconds = if self.min_duration_seconds >= self.max_duration_seconds {
            self.min_duration_seconds
        } else {
            rand::rng().random_range(self.min_duration_seconds..self.max_duration_seconds)
        };
        duration_from_secs(seconds)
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
