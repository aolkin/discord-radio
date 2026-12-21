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
        let at_deadline = match deadline {
            Some(next) => {
                Completed::at(Instant::now() + (next - Utc::now()).to_std().unwrap_or_default())
            }
            None => Completed::never(),
        };
        let changed = tokio::select! {
            _ = at_deadline => {
                crate::metrics::record_schedule_runner_tick("deadline");
                false
            }
            _ = schedule_changes.changed() => {
                crate::metrics::record_schedule_runner_tick("change");
                true
            }
            _ = Completed::at(Instant::now() + MAX_SLEEP) => {
                crate::metrics::record_schedule_runner_tick("max_sleep");
                let now = Utc::now();
                if deadline.is_none_or(|next| next > now) {
                    save_position(bot_state, now).await;
                    handled_through = now;
                }
                continue;
            }
        };
        let now = Utc::now();
        for due in due(&schedules, handled_through, now) {
            let schedule = &schedules[&due.guild_id];
            run_trigger(
                bot_state,
                due.guild_id,
                schedule,
                &schedule.triggers[due.index],
            )
            .instrument(guild_span!("schedule_trigger", due.guild_id))
            .await;
        }
        save_position(bot_state, now).await;
        handled_through = now;
        if changed {
            schedules = schedule_changes.borrow_and_update().clone();
        }
    }
}

async fn run_trigger(bot_state: Data, guild_id: GuildId, schedule: &Schedule, trigger: &Trigger) {
    let sent = async {
        let command = trigger.command.to_command(bot_state).await?;
        bot_state.send_to_dj(guild_id, command)
    }
    .await;
    if let Err(e) = sent {
        tracing::error!(
            "Schedule {:?} trigger {}: {e:#}",
            schedule.name,
            trigger.command
        );
        return;
    }
    tracing::info!(
        "Sent trigger of schedule {:?} to the DJ: {}",
        schedule.name,
        trigger.command
    );
    crate::metrics::record_schedule_trigger(
        guild_id.get(),
        &schedule.name,
        (&trigger.command).into(),
    );
    bot_state
        .log_dj_activity(
            guild_id.get(),
            "schedule_trigger".to_string(),
            serde_json::json!({
                "schedule": schedule.name,
                "rrule": trigger.rrule,
                "command": trigger.command,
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
