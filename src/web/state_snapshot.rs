use crate::activity::ActivityEntry;
use crate::audio::dj::state_machine::{ChannelStatus, PlaylistProgress};
use crate::audio::dj::tiered::TieredValue;
use crate::audio::multitrack::TrackSnapshot;
use crate::audio::presets::SignalParameters;
use crate::commands::dj::SCHEDULE_EVENT_COUNT;
use crate::messagers::Messager;
use crate::state::Data;
use serde::{Deserialize, Serialize};
use serenity::model::id::GuildId;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DJStateInfo {
    pub segment_type: String,
    pub details: String,
    pub requested: bool,
    pub playlist: Option<String>,
    pub progress: Option<PlaylistProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalPresetInfo {
    pub name: String,
    pub transitioning: bool,
    #[serde(flatten)]
    pub tier: TierInfo,
    pub parameters: Option<SignalParameters>,
    pub edited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuildState {
    pub guild_id: String,
    pub name: Option<String>,
    pub in_voice: bool,
    pub voice_channel_name: Option<String>,
    pub tracks: Vec<TrackSnapshot>,
    pub dj_state: DJStateInfo,
    pub dj_config: String,
    pub schedule: String,
    pub auto_channel: String,
    pub schedule_events: Vec<ScheduleEventInfo>,
    pub signal_preset: SignalPresetInfo,
    pub channel_status: ChannelStatusInfo,
    pub announcement_channels: Vec<AnnouncementChannelInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleEventInfo {
    pub time: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnouncementChannelInfo {
    pub channel_id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelStatusInfo {
    pub status: Option<String>,
    #[serde(flatten)]
    pub tier: TierInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierInfo {
    pub source: String,
    pub remaining_seconds: Option<f64>,
}

impl<T> From<&TieredValue<T>> for TierInfo {
    fn from(value: &TieredValue<T>) -> Self {
        Self {
            source: value.tier.to_string(),
            remaining_seconds: value.remaining.map(|remaining| remaining.as_secs_f64()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagerInfo {
    pub guild_id: String,
    pub channel_id: String,
    pub channel_name: Option<String>,
    pub name: String,
    pub active: bool,
    pub state: serde_json::Value,
    /// The names of the users in the messager's values, by id. A user the bot does not know is left out.
    pub users: BTreeMap<String, String>,
}

/// Reads the messager back from its state, because the messager itself belongs to its runner.
fn read_messager(state: &serde_json::Value) -> Option<Box<dyn Messager>> {
    Box::<dyn Messager>::deserialize(state)
        .inspect_err(|e| tracing::error!("Failed to read the state of a messager: {e:#}"))
        .ok()
}

fn user_names(
    bot_state: &Data,
    guild_id: GuildId,
    messager: &dyn Messager,
) -> BTreeMap<String, String> {
    messager
        .users()
        .into_iter()
        .filter_map(|id| Some((id.to_string(), bot_state.user_name(guild_id, id)?)))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotSnapshot {
    pub guilds: Vec<GuildState>,
    pub messagers: Vec<MessagerInfo>,
    pub version: String,
    pub commit_hash: String,
    pub current_activity: Option<ActivityEntry>,
}

impl BotSnapshot {
    pub async fn capture(bot_state: &Data) -> Self {
        let mut guilds = Vec::new();

        for (guild_id, guild) in bot_state.guild_radios() {
            // Check if guild is actually in voice
            let voice_channel_id = bot_state.get_voice_channel_id(guild_id).await;
            let in_voice = voice_channel_id.is_some();
            let voice_channel_name = voice_channel_id
                .and_then(|channel_id| bot_state.channel_name(guild_id, channel_id));

            let schedule = bot_state
                .schedule_choices
                .get(guild_id)
                .await
                .unwrap_or_default();
            let auto_channel = bot_state
                .auto_voice_channel(guild_id)
                .await
                .map(|channel_id| channel_id.to_string())
                .unwrap_or_default();
            let schedule_events = bot_state
                .schedules
                .get(&schedule)
                .map(|schedule| {
                    schedule
                        .upcoming(chrono::Utc::now(), SCHEDULE_EVENT_COUNT)
                        .into_iter()
                        .map(|event| ScheduleEventInfo {
                            time: event.time.format("%a %Y-%m-%d %H:%M %Z").to_string(),
                            command: event.trigger.command.to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();

            let tracks = guild.track_manager.get_all_tracks().await;

            let (dj_state, dj_config, preset, channel_status, announcement_channels) = {
                let dj_state_lock = guild.dj_manager.state();
                let state = dj_state_lock.read().await;
                (
                    dj_state_to_info(&state, bot_state),
                    state.config_name.clone(),
                    state.signal_preset(),
                    state.channel_status(),
                    state
                        .announcement_channels
                        .iter()
                        .map(|channel| AnnouncementChannelInfo {
                            channel_id: channel.to_string(),
                            name: bot_state.channel_name(guild_id, *channel),
                        })
                        .collect(),
                )
            };

            // Get signal preset info
            let processor = guild.audio_processor.read().await;

            let preset_tier = TierInfo::from(&preset);
            let preset_parameters = bot_state
                .preset_manager
                .get(&preset.value.name)
                .map(|saved| match processor.is_edited() {
                    true => {
                        let (effects, chain) = processor.chain().parts();
                        SignalParameters {
                            name: saved.name.clone(),
                            sources: processor.sources().entries(),
                            effects,
                            chain,
                        }
                    }
                    false => (*saved).clone(),
                });
            let signal_preset = SignalPresetInfo {
                name: preset.value.name,
                transitioning: processor.is_transitioning(),
                tier: preset_tier,
                parameters: preset_parameters,
                edited: processor.is_edited(),
            };

            let channel_status_tier = TierInfo::from(&channel_status);
            guilds.push(GuildState {
                guild_id: guild_id.to_string(),
                name: bot_state
                    .cache
                    .get()
                    .and_then(|cache| cache.guild(guild_id).map(|guild| guild.name.clone())),
                in_voice,
                voice_channel_name,
                tracks,
                dj_state,
                dj_config,
                schedule,
                auto_channel,
                schedule_events,
                signal_preset,
                channel_status: ChannelStatusInfo {
                    status: match channel_status.value {
                        ChannelStatus::Unmanaged => None,
                        ChannelStatus::Fixed(status) => Some(status),
                    },
                    tier: channel_status_tier,
                },
                announcement_channels,
            });
        }

        let messagers = bot_state
            .list_messagers()
            .into_iter()
            .map(|listed| MessagerInfo {
                guild_id: listed.guild_id.to_string(),
                channel_id: listed.channel_id.to_string(),
                channel_name: bot_state.channel_name(listed.guild_id, listed.channel_id),
                name: listed.name,
                active: listed.status.active,
                users: read_messager(&listed.status.state)
                    .map(|messager| user_names(bot_state, listed.guild_id, &*messager))
                    .unwrap_or_default(),
                state: listed.status.state,
            })
            .collect();

        // Get current bot activity
        let current_activity = bot_state.activity_manager.current().await;

        BotSnapshot {
            guilds,
            messagers,
            version: env!("BUILD_VERSION").to_string(),
            commit_hash: env!("BUILD_COMMIT_HASH").to_string(),
            current_activity,
        }
    }
}

fn dj_state_to_info(
    state: &crate::audio::dj::state_machine::DJState,
    bot_state: &Data,
) -> DJStateInfo {
    let display = state.segment.state_display();
    let elapsed = state.segment.elapsed().as_secs_f32();
    let time = match display.total {
        Some(total) => format!("{elapsed:.1}s / {:.1}s", total.as_secs_f32()),
        None => format!("{elapsed:.1}s"),
    };
    let details = match display.subject {
        Some(subject) => format!("{subject} ({time})"),
        None => time,
    };
    DJStateInfo {
        segment_type: state.segment.typetag_name().to_string(),
        details,
        requested: state.segment.requested,
        playlist: state.segment.playlist.clone(),
        progress: state.playlist_progress(bot_state.dj_config_manager),
    }
}
