use super::definition::GameDefinition;
use super::evaluate::{Event, NamedResult, evaluate, named_results};
use super::value::StoredValues;
use crate::messagers::{IncomingMessage, Messager, Response};
use anyhow::Context as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serenity::model::guild::Guild;
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunningGame {
    game: GameDefinition,
    settings: StoredValues,
    vars: StoredValues,
    named_results: BTreeMap<String, NamedResult>,
}

impl RunningGame {
    pub fn new(game: GameDefinition, settings: &StoredValues) -> anyhow::Result<Self> {
        let mut running = Self {
            settings: game.fill_settings(settings)?,
            vars: game.initial_vars()?,
            game,
            named_results: BTreeMap::new(),
        };
        running.update_named_results();
        Ok(running)
    }

    fn update_named_results(&mut self) {
        self.named_results = named_results(&self.game, &self.settings, &self.vars, Utc::now());
    }

    pub fn check_guild(&self, guild: &Guild) -> anyhow::Result<()> {
        self.game.check_guild(&self.settings, guild)
    }

    fn run(&mut self, event: Event<'_>) -> Vec<Response> {
        let outcome = evaluate(&self.game, &self.settings, &self.vars, event, Utc::now());
        for error in outcome.errors {
            tracing::error!("Game {:?} failed: {error:#}", self.game.name);
        }
        self.vars = outcome.vars;
        self.update_named_results();
        outcome.responses
    }
}

#[typetag::serde(name = "Game")]
impl Messager for RunningGame {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        self.run(Event::Message(message))
    }

    fn configure(
        &mut self,
        config: serde_json::Value,
        guild: &Guild,
    ) -> anyhow::Result<Vec<Response>> {
        let given = serde_json::from_value(config).context("reading the settings")?;
        let settings = self.game.fill_settings(&given)?;
        self.game.check_guild(&settings, guild)?;
        let old = std::mem::replace(&mut self.settings, settings);
        let names = self.game.settings.iter().map(|setting| &setting.name);
        let changed: Vec<_> = names
            .filter(|name| self.settings.get(*name) != old.get(*name))
            .cloned()
            .collect();
        Ok(changed
            .iter()
            .flat_map(|setting| self.run(Event::SettingChanged(setting)))
            .collect())
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.run(if active {
            Event::Activated
        } else {
            Event::Deactivated
        })
    }

    fn triggered(&mut self, trigger: &str) -> Vec<Response> {
        self.run(Event::Triggered(trigger))
    }
}
