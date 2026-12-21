use crate::schedule::Schedule;
use crate::state::Data;
use anyhow::Context;
use serenity::model::id::GuildId;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, watch};

pub struct ScheduleChoices {
    names: Mutex<HashMap<GuildId, String>>,
    schedules: watch::Sender<HashMap<GuildId, Arc<Schedule>>>,
}

impl Default for ScheduleChoices {
    fn default() -> Self {
        Self {
            names: Mutex::default(),
            schedules: watch::channel(HashMap::new()).0,
        }
    }
}

impl ScheduleChoices {
    pub async fn start(
        &'static self,
        bot_state: Data,
    ) -> anyhow::Result<watch::Receiver<HashMap<GuildId, Arc<Schedule>>>> {
        let mut names = self.names.lock().await;
        *names = bot_state
            .state_store
            .load_guild_schedules()
            .await
            .context("loading saved guild schedules")?;
        self.schedules
            .send_replace(build_schedules(&names, bot_state));
        drop(names);
        let mut schedule_changes = bot_state.dj_config_manager.schedules.subscribe();
        tokio::spawn(async move {
            loop {
                let _ = schedule_changes.recv().await;
                let names = self.names.lock().await;
                self.schedules
                    .send_replace(build_schedules(&names, bot_state));
            }
        });
        Ok(self.schedules.subscribe())
    }

    pub async fn get(&self, guild_id: GuildId) -> Option<String> {
        self.names.lock().await.get(&guild_id).cloned()
    }

    pub async fn set(&self, bot_state: Data, guild_id: GuildId, name: &str) -> anyhow::Result<()> {
        let mut names = self.names.lock().await;
        if name.is_empty() {
            bot_state
                .state_store
                .remove_guild_schedule(guild_id)
                .await
                .context("removing the guild schedule")?;
            names.remove(&guild_id);
        } else {
            bot_state.dj_config_manager.schedules.require(name)?;
            bot_state
                .state_store
                .save_guild_schedule(guild_id, name)
                .await
                .context("saving the guild schedule")?;
            names.insert(guild_id, name.to_string());
        }
        self.schedules
            .send_replace(build_schedules(&names, bot_state));
        Ok(())
    }
}

fn build_schedules(
    names: &HashMap<GuildId, String>,
    bot_state: Data,
) -> HashMap<GuildId, Arc<Schedule>> {
    names
        .iter()
        .filter_map(|(guild_id, name)| {
            Some((*guild_id, bot_state.dj_config_manager.schedules.get(name)?))
        })
        .collect()
}
