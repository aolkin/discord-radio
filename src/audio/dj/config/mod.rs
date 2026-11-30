use crate::audio::dj::announcement::Announcement;
use crate::audio::dj::segments::{
    CommonSegmentPlaybackConfig, LoopDefaults, NoiseEntry, NoiseSegment, Segment, TrackEntry,
    TrackSegment, TtsMessageDefaults, TtsMessageEntry, TtsSegment,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::audio::dj::tiered::TimedValue;
use crate::audio::dj::weighted_choice::{
    Identity, Weighted, WeightedPool, ambassador_impl_Weighted,
};
use crate::bucket::registry::{RegistryEntry, garde_error};
use crate::state::Data;
use ambassador::Delegate;
use anyhow::anyhow;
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
pub struct DJConfig {
    #[garde(skip)]
    pub name: String,
    #[garde(skip)]
    pub pools: BTreeMap<String, PoolConfig>,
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
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Playback {
    #[default]
    Single,
    All,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct PoolConfig {
    pub weight: NonZeroU32,
    #[serde(default)]
    pub playback: Playback,
    #[serde(default)]
    pub order: Order,
    #[serde(default)]
    pub segment_defaults: SegmentDefaults,
}

#[derive(Debug, Clone)]
pub struct ConfiguredPool {
    pub weight: u32,
    pub playback: Playback,
    pub order: Order,
    pub segment_defaults: SegmentDefaults,
    pub file: Arc<Pool>,
}

pub struct LoadedConfig {
    pub config: Arc<DJConfig>,
    pub pools: Arc<[ConfiguredPool]>,
}

#[field_trait_impl(WeightedPool<ChannelStatusEntry>)]
#[derive(Deserialize, Serialize, Debug, Default)]
pub struct ChannelStatuses {
    pub entries: Arc<[ChannelStatusEntry]>,
}

impl garde::Validate for ChannelStatuses {
    type Context = ();

    fn validate_into(
        &self,
        ctx: &(),
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        validate_entries("entries", &self.entries, ctx, parent, report);
    }
}

pub fn validate_entries<T: garde::Validate>(
    field: &str,
    entries: &[T],
    ctx: &T::Context,
    parent: &mut dyn FnMut() -> garde::Path,
    report: &mut garde::Report,
) {
    let path = parent().join(field);
    garde::Validate::validate_into(entries, ctx, &mut || path.clone(), report);
}

#[derive(Deserialize, Serialize, Debug)]
pub struct Pool {
    pub name: String,
    #[serde(default)]
    pub segment_defaults: SegmentDefaults,
    pub entries: Arc<[PoolEntry]>,
}

impl garde::Validate for Pool {
    type Context = ();

    fn validate_into(
        &self,
        ctx: &(),
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        self.segment_defaults
            .validate_into(ctx, &mut || parent().join("segment_defaults"), report);
        if self.entries.iter().all(|entry| entry.weight() == 0) {
            report.append(
                parent().join("entries"),
                garde::Error::new("pool has no entry with weight above 0"),
            );
        }
        let loop_defaults = self.segment_defaults.tts_config().loop_defaults();
        validate_entries("entries", &self.entries, &loop_defaults, parent, report);
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, garde::Validate)]
pub struct SegmentDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(dive)]
    pub tts_config: Option<TtsMessageDefaults>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(skip)]
    pub signal_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(skip)]
    pub channel_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(skip)]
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
impl Weighted for ConfiguredPool {
    fn identity(&self) -> Identity {
        Identity::of(&self.file.name)
    }
}

impl RegistryEntry for Pool {
    const KIND: &'static str = "pool";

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
#[garde(context(LoopDefaults))]
pub enum PoolEntry {
    Track(#[garde(dive)] TrackEntry),
    Tts(#[garde(dive)] TtsMessageEntry),
    Noise(#[garde(dive)] NoiseEntry),
}

impl PoolEntry {
    pub async fn segment(
        &self,
        segment_defaults: &SegmentDefaults,
        bot_state: &Data,
    ) -> Box<dyn Segment> {
        match self {
            PoolEntry::Track(track) => Box::new(
                TrackSegment::from_entry(
                    track.clone(),
                    segment_defaults,
                    &bot_state.duration_cache,
                )
                .await,
            ),
            PoolEntry::Tts(message) => Box::new(TtsSegment::from_entry(
                message.clone(),
                segment_defaults,
                bot_state,
            )),
            PoolEntry::Noise(noise) => Box::new(NoiseSegment::from_entry(noise, segment_defaults)),
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
pub struct ChannelStatusEntry {
    #[garde(skip)]
    pub status: String,
    #[garde(skip)]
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
    #[garde(custom(seconds))]
    pub min_duration_seconds: f32,
    #[garde(custom(seconds), custom(above(self.min_duration_seconds)))]
    pub max_duration_seconds: f32,
}

fn above(min: f32) -> impl FnOnce(&f32, &()) -> garde::Result {
    move |max, _| {
        if min >= *max {
            return Err(garde::Error::new(
                "must be greater than min_duration_seconds",
            ));
        }
        Ok(())
    }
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

pub fn seconds<C>(seconds: &f32, _: &C) -> garde::Result {
    if !(seconds.is_finite() && *seconds >= 0.0) {
        return Err(garde::Error::new(format!(
            "{seconds} is not a non-negative number of seconds"
        )));
    }
    Ok(())
}

pub fn optional_seconds(seconds: Option<f32>, name: &str) -> anyhow::Result<Option<Duration>> {
    seconds
        .map(|seconds| {
            self::seconds(&seconds, &()).map_err(|e| anyhow!("{name}: {e}"))?;
            Ok(Duration::from_secs_f32(seconds))
        })
        .transpose()
}
