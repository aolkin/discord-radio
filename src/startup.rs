use crate::audio::multitrack::StartTrackArgs;
use crate::logging::guild_span;
use crate::messagers::MessagerRunner;
use crate::persistence::MultiTrackPlaybackState;
use crate::state::Data;
use anyhow::Context;
use serenity::model::id::GuildId;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
use tracing::Instrument;

pub async fn restore_voice_channels(bot_state: Data) -> anyhow::Result<()> {
    let saved_channels = bot_state
        .state_store
        .load_voice_channels()
        .await
        .context("loading saved voice channels")?;

    if saved_channels.is_empty() {
        tracing::info!("No saved voice channels found");
    } else {
        tracing::info!("Restoring {} voice channel(s)", saved_channels.len());
    }

    for (guild_id, channel_id) in saved_channels {
        let span = guild_span!("restore_voice", guild_id);
        async {
            match bot_state.join_voice_channel(guild_id, channel_id).await {
                Ok(()) => tracing::info!("Rejoined voice channel {}", channel_id),
                Err(e) => {
                    crate::metrics::record_discord_api_error(
                        Some(guild_id.get()),
                        "join_voice_channel",
                    );
                    tracing::error!("Failed to rejoin voice channel {}: {e:#}", channel_id);
                    let _ = bot_state.state_store.remove_voice_channel(guild_id).await;
                }
            }
        }
        .instrument(span)
        .await;
    }

    Ok(())
}

pub async fn restore_multitrack_playback(bot_state: Data) -> anyhow::Result<()> {
    let saved_multitrack = bot_state
        .state_store
        .load_multitrack_playbacks()
        .await
        .context("loading saved multitrack playbacks")?;

    if saved_multitrack.is_empty() {
        tracing::info!("No saved multitrack playbacks found");
        return Ok(());
    }

    tracing::info!(
        "Restoring {} multitrack playback state(s)",
        saved_multitrack.len()
    );

    for (guild_id, multitrack_state) in saved_multitrack {
        restore_guild_multitrack(bot_state, guild_id, multitrack_state).await;
    }

    Ok(())
}

#[tracing::instrument(skip_all, fields(guild_id = guild_id.get()))]
async fn restore_guild_multitrack(
    bot_state: Data,
    guild_id: GuildId,
    multitrack_state: MultiTrackPlaybackState,
) {
    if multitrack_state.tracks.is_empty() {
        return;
    }
    tracing::info!("Restoring {} track(s)", multitrack_state.tracks.len());

    let manager = match bot_state.load(guild_id).await {
        Ok((radio, _)) => radio.track_manager,
        Err(e) => {
            tracing::error!("Failed to load the guild to restore its tracks: {e:#}");
            return;
        }
    };

    for track in multitrack_state.tracks {
        let start_position = if let Some(start_time) = track.start_time {
            match start_time.elapsed() {
                Ok(elapsed) => {
                    let duration = bot_state.duration_cache.get_duration(&track.filename).await;

                    let position = if let Some(track_duration) = duration {
                        if track.loops && track_duration >= Duration::from_secs(1) {
                            let seek_position = Duration::from_nanos_u128(
                                elapsed.as_nanos() % track_duration.as_nanos(),
                            );
                            tracing::info!(
                                "Track '{}' was playing for {:.2?}, seeking to {:.2?} (duration: {:.2?})",
                                track.name,
                                elapsed,
                                seek_position,
                                track_duration
                            );
                            seek_position
                        } else {
                            tracing::info!(
                                "Track '{}' was playing for {:.2?} before restart",
                                track.name,
                                elapsed
                            );
                            elapsed
                        }
                    } else {
                        tracing::info!(
                            "Track '{}' was playing for {:.2?} before restart (duration unknown)",
                            track.name,
                            elapsed
                        );
                        elapsed
                    };

                    Some(position)
                }
                Err(_) => None,
            }
        } else {
            None
        };

        let name = track.name.clone();
        let filename = track.filename;
        let volume = track.volume;
        let loops = track.loops;
        if let Err(e) = manager
            .start_track(StartTrackArgs {
                name,
                filename,
                volume,
                fade: Duration::from_secs(1),
                loops,
                start_position,
            })
            .await
        {
            tracing::warn!("Failed to restore track '{}': {e:#}", track.name);
        }
    }
}

pub async fn restore_messagers(bot_state: Data) -> anyhow::Result<()> {
    let saved = bot_state
        .state_store
        .load_messagers()
        .await
        .context("loading saved messagers")?;
    tracing::info!("Restoring {} messager(s)", saved.len());
    let mut runners: HashMap<_, BTreeMap<_, _>> = HashMap::new();
    for binding in saved {
        let channel_id = binding.channel_id;
        let name = binding.name.clone();
        let runner = match MessagerRunner::spawn(bot_state, binding) {
            Ok(runner) => runner,
            Err(e) => {
                tracing::error!("Failed to restore messager {name:?}: {e:#}");
                continue;
            }
        };
        runners.entry(channel_id).or_default().insert(name, runner);
    }
    *bot_state.messagers.lock().unwrap() = runners;
    Ok(())
}
