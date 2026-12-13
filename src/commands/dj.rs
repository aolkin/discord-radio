use crate::audio::dj::manager::{
    AdvanceDjStateRequest, ChannelStatusRequest, ConfigureRequest, DJCommand, IdleRequest,
    ScheduleRequest, SignalPresetRequest, TtsMessageRequest,
};
use crate::audio::dj::state_machine::ChannelStatus;
use crate::audio::dj::tiered::ConfigurableTier;
use crate::commands::utils;
use crate::commands::utils::{Context, require_guild};
use anyhow::{Context as _, bail};
use serenity::all::{ChannelId, ChannelType, CreateAutocompleteResponse};
use std::path::Path;

/// Join a voice channel to broadcast audio
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn join(
    ctx: Context<'_>,
    #[description = "Voice channel to join and broadcast audio"] channel: ChannelId,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;
    let user_id = ctx.author().id;

    tracing::info!("User {} executed dj join for channel {}", user_id, channel,);

    ctx.defer_ephemeral().await?;

    let channel_info = utils::get_channel_details(ctx, channel).await?;

    if channel_info
        .guild()
        .is_none_or(|guild_channel| guild_channel.kind != ChannelType::Voice)
    {
        tracing::warn!("Channel {} is not a voice channel", channel);
        ctx.say("The specified channel is not a voice channel!")
            .await?;
        return Ok(());
    }

    ctx.data()
        .join_voice_channel(guild_id, channel)
        .await
        .context("Failed to join the voice channel")?;

    ctx.say(format!("Joined voice channel <#{}>", channel))
        .await?;

    Ok(())
}

/// Have the DJ play a text message as TTS audio
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn tts(
    ctx: Context<'_>,
    #[description = "Message to convert to speech and play"] message: String,
    #[description = "Volume 0.0-2.0 (0=silence, 1.0=unity, 2.0=+18dB boost, default 1.0)"]
    volume: Option<f32>,
    #[description = "Times to loop the message (default from the playlist's TTS config)"]
    loops: Option<u32>,
    #[description = "Playlist to take segment defaults from"]
    #[autocomplete = "autocomplete_playlist"]
    playlist: Option<String>,
    #[description = "Encoding (default from the playlist's TTS config)"]
    #[autocomplete = "autocomplete_tts_encoding"]
    encoding: Option<String>,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;
    let user_id = ctx.author().id;

    tracing::info!(
        "User {} executed dj tts with message '{}'",
        user_id,
        message,
    );

    let request = TtsMessageRequest {
        message: message.clone(),
        volume,
        loops,
        encoding,
        playlist,
    };
    garde::Validate::validate_with(&request, ctx.data()).context("Failed to play message")?;
    let command = DJCommand::ForceTtsMessage(request);

    let reply = ctx
        .send(
            poise::CreateReply::default()
                .content("Playing message...")
                .ephemeral(true),
        )
        .await?;

    ctx.data()
        .send_to_dj(guild_id, command)
        .context("Failed to play message")?;
    let loops_text = match loops {
        Some(n) => format!("{n} loops"),
        None => "default loop count".to_string(),
    };
    let content = format!(
        "Playing message: \"{}\" ({}, volume {})",
        message,
        loops_text,
        volume.unwrap_or(1.0)
    );
    reply
        .edit(
            ctx,
            poise::CreateReply::default()
                .content(content)
                .ephemeral(true),
        )
        .await?;

    Ok(())
}

/// Have the DJ play an audio track now
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn track(
    ctx: Context<'_>,
    #[description = "Audio filename"]
    #[autocomplete = "autocomplete_audio_file"]
    filename: String,
    #[description = "Volume 0.0-2.0 (0=silence, 1.0=unity, 2.0=+18dB boost, default 1.0)"]
    volume: Option<f32>,
    #[description = "Start position in seconds (default 0)"] start_position: Option<f32>,
    #[description = "Seconds to play (default: track length)"] duration: Option<f32>,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;
    let user_id = ctx.author().id;

    tracing::info!(
        "User {} executed dj track with file '{}'",
        user_id,
        filename,
    );

    ctx.defer_ephemeral().await?;

    let request = crate::audio::dj::manager::TrackRequest {
        filename: filename.clone(),
        volume,
        start_position,
        duration,
    };
    garde::Validate::validate(&request)?;

    ctx.data()
        .file_resolver
        .resolve(&filename)
        .await
        .context("Failed to resolve audio file")?;
    let command = DJCommand::ForceTrack(request);

    ctx.data()
        .send_to_dj(guild_id, command)
        .context("Failed to use DJ for track playback")?;
    ctx.say(format!(
        "DJ is now playing track: {} (volume {})",
        filename,
        volume.unwrap_or(1.0)
    ))
    .await?;

    Ok(())
}

/// Have the DJ go idle now, optionally playing a signal preset
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn idle(
    ctx: Context<'_>,
    #[description = "Signal preset to play (default: none)"]
    #[autocomplete = "autocomplete_preset"]
    signal_preset: Option<String>,
    #[description = "Seconds to stay idle (default: until the DJ is advanced)"] duration: Option<
        f32,
    >,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!(
        "User {} executed dj idle with signal preset {:?}",
        ctx.author().id,
        signal_preset,
    );

    ctx.defer_ephemeral().await?;

    let request = IdleRequest {
        signal_preset: signal_preset.clone(),
        duration,
    };
    garde::Validate::validate_with(&request, ctx.data())?;

    ctx.data()
        .send_to_dj(guild_id, DJCommand::ForceIdle(request))
        .context("Failed to make the DJ idle")?;
    let what = match &signal_preset {
        Some(preset) => format!("playing signal preset '{preset}'"),
        None => "idle".to_string(),
    };
    let until = match duration {
        Some(seconds) => format!("for {seconds}s"),
        None => "until advanced".to_string(),
    };
    ctx.say(format!("DJ is now {what} {until}")).await?;

    Ok(())
}

fn has_audio_extension(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        matches!(
            ext.to_string_lossy().to_lowercase().as_str(),
            "mp3" | "ogg" | "wav" | "flac"
        )
    })
}

fn autocomplete_response(choices: Vec<String>) -> CreateAutocompleteResponse {
    choices
        .into_iter()
        .fold(CreateAutocompleteResponse::new(), |response, choice| {
            response.add_string_choice(choice.clone(), choice)
        })
}

async fn autocomplete_audio_file(ctx: Context<'_>, partial: &'_ str) -> CreateAutocompleteResponse {
    let mut results: Vec<String> = ctx
        .data()
        .file_resolver
        .list(partial)
        .await
        .into_iter()
        .filter(|filename| filename.ends_with('/') || has_audio_extension(Path::new(filename)))
        .collect();
    results.sort();
    results.truncate(25);
    autocomplete_response(results)
}

async fn autocomplete_playlist(ctx: Context<'_>, partial: &'_ str) -> CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let mut playlists: Vec<String> = ctx
        .data()
        .dj_config_manager
        .playlists
        .list()
        .into_iter()
        .filter(|name| name.to_lowercase().contains(&partial))
        .collect();
    playlists.sort();
    playlists.truncate(25);
    autocomplete_response(playlists)
}

async fn autocomplete_tts_encoding(
    ctx: Context<'_>,
    partial: &'_ str,
) -> CreateAutocompleteResponse {
    let mut encodings: Vec<String> = ctx
        .data()
        .tts_encodings
        .names()
        .into_iter()
        .filter(|name| name.starts_with(partial))
        .collect();
    encodings.truncate(25);
    autocomplete_response(encodings)
}

async fn autocomplete_schedule(ctx: Context<'_>, partial: &'_ str) -> CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let mut schedules: Vec<String> = ctx
        .data()
        .dj_config_manager
        .schedules
        .list()
        .into_iter()
        .filter(|name| name.to_lowercase().contains(&partial))
        .collect();
    schedules.sort();
    schedules.truncate(25);
    autocomplete_response(schedules)
}

async fn autocomplete_preset(ctx: Context<'_>, partial: &'_ str) -> CreateAutocompleteResponse {
    let registry = &ctx.data().preset_manager;
    let mut presets: Vec<String> = registry
        .list()
        .into_iter()
        .filter(|name| name.starts_with(partial))
        .collect();
    presets.sort();
    presets
        .into_iter()
        .fold(CreateAutocompleteResponse::new(), |response, name| {
            let label = if registry.is_default(&name) {
                format!("{name} (Default)")
            } else {
                name.clone()
            };
            response.add_string_choice(label, name)
        })
}

fn for_duration(duration: Option<f32>) -> String {
    duration
        .map(|seconds| format!(" for {seconds}s"))
        .unwrap_or_default()
}

async fn set_dj_preset(
    ctx: Context<'_>,
    preset: Option<String>,
    fade_duration: Option<f32>,
    duration: Option<f32>,
    label: &str,
    tier: ConfigurableTier,
) -> anyhow::Result<()> {
    ctx.defer_ephemeral().await?;

    let guild_id = require_guild(ctx)?;

    let message = match &preset {
        Some(preset) => format!("DJ {label} set to '{preset}'{}", for_duration(duration)),
        None => format!("DJ {label} cleared"),
    };
    let request = SignalPresetRequest {
        tier,
        preset,
        fade_duration,
        duration,
    };
    garde::Validate::validate_with(&request, ctx.data())?;
    ctx.data()
        .send_to_dj(guild_id, request.into())
        .with_context(|| format!("Failed to update DJ {label}"))?;
    ctx.say(message).await?;

    Ok(())
}

fn tier_for(override_tier: Option<bool>) -> ConfigurableTier {
    if override_tier.unwrap_or(false) {
        ConfigurableTier::Override
    } else {
        ConfigurableTier::Manual
    }
}

/// Set or clear the DJ's signal preset (background by default, or the override that beats all others)
#[poise::command(slash_command, guild_only)]
pub async fn signal_preset(
    ctx: Context<'_>,
    #[description = "Preset name (omit to clear: background returns to rotation)"]
    #[autocomplete = "autocomplete_preset"]
    preset: Option<String>,
    #[description = "Fade duration in seconds when setting (default: 2.0 for the override)"]
    fade_duration: Option<f32>,
    #[description = "Seconds the preset lasts (default: until cleared)"] duration: Option<f32>,
    #[description = "Set the override instead of the background preset (default: false)"]
    r#override: Option<bool>,
) -> anyhow::Result<()> {
    let tier = tier_for(r#override);
    let label = match tier {
        ConfigurableTier::Override => "preset override",
        _ => "background preset",
    };
    set_dj_preset(ctx, preset, fade_duration, duration, label, tier).await
}

/// Set or clear the DJ's channel status (background by default, or the override that beats all others)
#[poise::command(slash_command, guild_only)]
pub async fn channel_status(
    ctx: Context<'_>,
    #[description = "Channel status (omit to clear: background returns to rotation)"]
    status: Option<String>,
    #[description = "Seconds the status lasts (default: until cleared)"] duration: Option<f32>,
    #[description = "Set the override instead of the background status (default: false)"]
    r#override: Option<bool>,
    #[description = "Override only: leave the channel status unmanaged (default: false)"]
    unmanaged: Option<bool>,
) -> anyhow::Result<()> {
    ctx.defer_ephemeral().await?;

    let guild_id = require_guild(ctx)?;

    let tier = tier_for(r#override);
    let unmanaged = unmanaged.unwrap_or(false);
    let label = match tier {
        ConfigurableTier::Override => "override",
        _ => "background",
    };
    if unmanaged && !matches!(tier, ConfigurableTier::Override) {
        bail!("The unmanaged option needs override set to true");
    }
    if unmanaged && status.is_some() {
        bail!("Give either a status or unmanaged, not both");
    }

    let (new_status, message) = if unmanaged {
        (
            Some(ChannelStatus::Unmanaged),
            format!(
                "DJ channel status {label} set to unmanaged{}; the current status stays as it is",
                for_duration(duration)
            ),
        )
    } else if let Some(status) = status {
        (
            Some(ChannelStatus::Fixed(status.clone())),
            format!(
                "DJ channel status {label} set to {status:?}{}",
                for_duration(duration)
            ),
        )
    } else {
        (None, format!("DJ channel status {label} cleared"))
    };
    let request = ChannelStatusRequest {
        tier,
        status: new_status,
        duration,
    };
    garde::Validate::validate(&request)?;
    ctx.data()
        .send_to_dj(guild_id, request.into())
        .with_context(|| format!("Failed to update DJ channel status {label}"))?;
    ctx.say(message).await?;

    Ok(())
}

/// Control the radio DJ
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "ADMINISTRATOR",
    subcommands(
        "join",
        "skip",
        "idle",
        "track",
        "tts",
        "status",
        "configure",
        "schedule",
        "announcements",
        "signal_preset",
        "channel_status"
    )
)]
pub async fn dj(_ctx: Context<'_>) -> anyhow::Result<()> {
    Ok(())
}

/// Switch the DJ to a configuration
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn configure(
    ctx: Context<'_>,
    #[description = "DJ configuration name"] config: String,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!(
        "User {} executed dj configure with config {:?}",
        ctx.author().id,
        config,
    );

    ctx.defer_ephemeral().await?;

    let request = ConfigureRequest {
        config: config.clone(),
    };
    let command = request
        .into_command(ctx.data())
        .context("Failed to configure DJ")?;
    ctx.data()
        .send_to_dj(guild_id, command)
        .context("Failed to configure DJ")?;

    ctx.say(format!("DJ configured: configuration '{config}'"))
        .await?;

    Ok(())
}

/// Manage the schedule the DJ follows
#[poise::command(
    slash_command,
    guild_only,
    subcommands("schedule_set", "schedule_clear", "schedule_show")
)]
pub async fn schedule(_ctx: Context<'_>) -> anyhow::Result<()> {
    Ok(())
}

/// Follow a schedule
#[poise::command(slash_command, guild_only, rename = "set")]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn schedule_set(
    ctx: Context<'_>,
    #[description = "Schedule name"]
    #[autocomplete = "autocomplete_schedule"]
    schedule: String,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!(
        "User {} executed dj schedule set with schedule {:?}",
        ctx.author().id,
        schedule,
    );

    ctx.defer_ephemeral().await?;

    let command = ScheduleRequest {
        schedule: Some(schedule.clone()),
    }
    .into_command(ctx.data())
    .context("Failed to set DJ schedule")?;
    ctx.data()
        .send_to_dj(guild_id, command)
        .context("Failed to set DJ schedule")?;

    ctx.say(format!("DJ now follows schedule '{schedule}'"))
        .await?;

    Ok(())
}

/// Stop following a schedule
#[poise::command(slash_command, guild_only, rename = "clear")]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn schedule_clear(ctx: Context<'_>) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!("User {} executed dj schedule clear", ctx.author().id);

    ctx.defer_ephemeral().await?;

    ctx.data()
        .send_to_dj(guild_id, DJCommand::SetSchedule(None))
        .context("Failed to clear DJ schedule")?;

    ctx.say("DJ no longer follows a schedule").await?;

    Ok(())
}

/// List the next events of the schedule
#[poise::command(slash_command, guild_only, rename = "show")]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn schedule_show(ctx: Context<'_>) -> anyhow::Result<()> {
    const EVENT_COUNT: usize = 5;
    let guild_id = require_guild(ctx)?;

    tracing::info!("User {} executed dj schedule show", ctx.author().id);

    ctx.defer_ephemeral().await?;

    let name = ctx
        .data()
        .require_radio(guild_id)?
        .dj_manager
        .state()
        .read()
        .await
        .schedule_name
        .clone();
    let Some(name) = name else {
        ctx.say("The DJ is not following a schedule").await?;
        return Ok(());
    };
    let schedule = ctx.data().dj_config_manager.schedules.require(&name)?;
    let events = schedule.upcoming(chrono::Utc::now(), EVENT_COUNT);
    if events.is_empty() {
        ctx.say(format!("Schedule **{name}** has no upcoming events"))
            .await?;
        return Ok(());
    }
    let lines: Vec<_> = events
        .iter()
        .map(|event| {
            format!(
                "<t:{}:R> {} ({}): {}",
                event.time.timestamp(),
                event.time.format("%a %Y-%m-%d %H:%M"),
                schedule.timezone,
                event.trigger.command
            )
        })
        .collect();
    ctx.say(format!(
        "Next events of schedule **{name}**:\n{}",
        lines.join("\n")
    ))
    .await?;

    Ok(())
}

/// Manage the channels the DJ announces in
#[poise::command(
    slash_command,
    guild_only,
    subcommands("announcements_add", "announcements_remove")
)]
pub async fn announcements(_ctx: Context<'_>) -> anyhow::Result<()> {
    Ok(())
}

/// Announce in a text channel too
#[poise::command(slash_command, guild_only, rename = "add")]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn announcements_add(
    ctx: Context<'_>,
    #[description = "Text channel for announcements"]
    #[channel_types("Text")]
    channel: ChannelId,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!(
        "User {} executed dj announcements add with channel {}",
        ctx.author().id,
        channel,
    );

    ctx.defer_ephemeral().await?;

    ctx.data()
        .send_to_dj(guild_id, DJCommand::AddAnnouncementChannel(channel))
        .context("Failed to add DJ announcement channel")?;

    ctx.say(format!("DJ announcements will also go to <#{channel}>"))
        .await?;

    Ok(())
}

/// Stop announcing in a channel
#[poise::command(slash_command, guild_only, rename = "remove")]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn announcements_remove(
    ctx: Context<'_>,
    #[description = "Channel to stop announcing in"] channel: ChannelId,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!(
        "User {} executed dj announcements remove with channel {}",
        ctx.author().id,
        channel,
    );

    ctx.defer_ephemeral().await?;

    let listed = ctx
        .data()
        .require_radio(guild_id)?
        .dj_manager
        .state()
        .read()
        .await
        .announcement_channels
        .contains(&channel);
    if !listed {
        ctx.say(format!("<#{channel}> is not an announcement channel"))
            .await?;
        return Ok(());
    }

    ctx.data()
        .send_to_dj(guild_id, DJCommand::RemoveAnnouncementChannel(channel))
        .context("Failed to remove DJ announcement channel")?;

    ctx.say(format!("DJ announcements no longer go to <#{channel}>"))
        .await?;

    Ok(())
}

/// Skip to the DJ's next state
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn skip(
    ctx: Context<'_>,
    #[description = "Only advance to a segment from this playlist (default: any)"]
    #[autocomplete = "autocomplete_playlist"]
    playlist: Option<String>,
) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;

    tracing::info!("User {} executed dj skip {:?}", ctx.author().id, playlist);

    ctx.defer_ephemeral().await?;

    let request = AdvanceDjStateRequest { playlist };
    garde::Validate::validate_with(&request, ctx.data()).context("Failed to skip")?;
    ctx.data()
        .send_to_dj(guild_id, DJCommand::ForceAdvance(request.playlist.clone()))
        .context("Failed to skip")?;
    let playlist = request.playlist;

    let message = match playlist {
        Some(playlist) => format!("Skipping to a segment from playlist {playlist:?}"),
        None => "Skipping".to_string(),
    };
    ctx.say(message).await?;

    Ok(())
}

/// Get the current state of the DJ
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.guild_id().map(|id| id.get())))]
pub async fn status(ctx: Context<'_>) -> anyhow::Result<()> {
    let guild_id = require_guild(ctx)?;
    let user_id = ctx.author().id;

    tracing::info!("User {} executed dj status", user_id);

    ctx.defer_ephemeral().await?;

    let state_arc = ctx.data().require_radio(guild_id)?.dj_manager.state();

    let state = state_arc.read().await;

    // Get current signal preset information
    let preset = state.signal_preset();
    let preset_info = format!(
        "\nSignal Preset: **{}** ({})",
        preset.value.name, preset.tier
    );

    let announcement_info = if state.announcement_channels.is_empty() {
        "\nAnnouncement Channels: none".to_string()
    } else {
        let mentions: Vec<_> = state
            .announcement_channels
            .iter()
            .map(|channel| format!("<#{channel}>"))
            .collect();
        format!("\nAnnouncement Channels: {}", mentions.join(", "))
    };

    let kind = state.segment.typetag_name();
    let display = state.segment.state_display();
    let elapsed = state.segment.elapsed().as_secs();
    let time = match display.total {
        Some(total) => format!("{elapsed}/{}s", total.as_secs()),
        None => format!("{elapsed}s elapsed"),
    };
    let state_description = match display.subject {
        Some(subject) => format!("{kind}: **{subject}** ({time})"),
        None => format!("{kind} ({time})"),
    };

    let playlist_info = match state.segment.playlist.as_deref() {
        Some(playlist) => match state.playlist_progress(ctx.data().dj_config_manager) {
            Some(progress) => format!(
                "\nPlaylist: **{playlist}** ({} of {})",
                progress.played, progress.total
            ),
            None => format!("\nPlaylist: **{playlist}**"),
        },
        None => String::new(),
    };

    let requested_info = if state.segment.requested {
        "\nRequested"
    } else {
        ""
    };

    ctx.say(format!(
        "DJ State: {state_description}{playlist_info}{requested_info}{preset_info}{announcement_info}"
    ))
    .await?;

    Ok(())
}
