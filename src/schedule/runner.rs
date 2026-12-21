use crate::audio::dj::segments::Completed;
use crate::logging::guild_span;
use crate::schedule::due::{due, next_deadline};
use crate::schedule::{Schedule, Trigger};
use crate::state::Data;
use anyhow::Context;
use chrono::{DateTime, Utc};
use serenity::model::id::GuildId;
use std::time::{Duration, Instant};
use tracing::Instrument;

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum TickType {
    Deadline,
    Change,
    MaxSleep,
}
const MAX_SLEEP: Duration = Duration::from_secs(60);

pub async fn run(bot_state: Data) -> anyhow::Result<()> {
    let mut schedule_changes = bot_state.schedule_choices.start(bot_state).await?;
    let mut schedules = schedule_changes.borrow_and_update().clone();
    let mut handled_through = bot_state
        .state_store
        .load_schedule_run_through()
        .await
        .context("loading the schedule position")?
        .unwrap_or_else(Utc::now);
    loop {
        let deadline = next_deadline(&schedules, handled_through);
        let at_deadline = deadline.map(Completed::on).unwrap_or_default();
        let tick = tokio::select! {
            _ = at_deadline => TickType::Deadline,
            _ = schedule_changes.changed() => TickType::Change,
            _ = Completed::at(Instant::now() + MAX_SLEEP) => TickType::MaxSleep,
        };
        crate::metrics::record_schedule_runner_tick(tick.into());
        let now = Utc::now();
        if deadline.is_some_and(|next| next <= now) {
            for due in due(&schedules, handled_through, now) {
                run_trigger(bot_state, due.guild_id, due.schedule, due.trigger)
                    .instrument(guild_span!("schedule_trigger", due.guild_id))
                    .await;
            }
        }
        save_position(bot_state, now).await;
        handled_through = now;
        if tick == TickType::Change {
            schedules = schedule_changes.borrow_and_update().clone();
        }
    }
}

async fn run_trigger(bot_state: Data, guild_id: GuildId, schedule: &Schedule, trigger: &Trigger) {
    if let Err(e) = trigger.command.run(bot_state, guild_id).await {
        crate::metrics::record_schedule_trigger_failure(
            guild_id.get(),
            &schedule.name,
            trigger.command.name(),
        );
        tracing::error!(
            "Schedule {:?} trigger {}: {e:#}",
            schedule.name,
            trigger.command
        );
        bot_state
            .log_dj_activity(
                guild_id.get(),
                "schedule_trigger_failed".to_string(),
                serde_json::json!({
                    "schedule": schedule.name,
                    "command": trigger.command.to_string(),
                    "error": format!("{e:#}"),
                }),
            )
            .await;
        return;
    }
    tracing::info!(
        "Ran trigger of schedule {:?}: {}",
        schedule.name,
        trigger.command
    );
    crate::metrics::record_schedule_trigger(guild_id.get(), &schedule.name, trigger.command.name());
    bot_state
        .log_dj_activity(
            guild_id.get(),
            "schedule_trigger".to_string(),
            serde_json::json!({
                "schedule": schedule.name,
                "rrule": trigger.rrule,
                "command": trigger.command.to_string(),
            }),
        )
        .await;
}

async fn save_position(bot_state: Data, position: DateTime<Utc>) {
    if let Err(e) = bot_state
        .state_store
        .save_schedule_run_through(position)
        .await
    {
        tracing::error!("Failed to save the schedule position: {e:#}");
    }
}
