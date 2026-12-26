use super::definition::GameDefinition;
use super::evaluate::{Event, NamedResult, evaluate, named_results};
use super::value::StoredValues;
use crate::messagers::{IncomingMessage, Messager, Response};
use anyhow::Context as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serenity::model::guild::Guild;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunningGame {
    game: Arc<GameDefinition>,
    #[serde(default)]
    settings: Arc<StoredValues>,
    #[serde(default)]
    vars: StoredValues,
    named_results: BTreeMap<String, NamedResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latest_error: Option<RuleError>,
}

/// Why a rule failed, and the player's message it ran for.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleError {
    problem: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

impl RunningGame {
    pub fn new(game: GameDefinition, settings: &StoredValues) -> anyhow::Result<Self> {
        let mut running = Self {
            settings: Arc::new(game.fill_settings(settings)?),
            vars: game.initial_vars()?,
            game: Arc::new(game),
            latest_error: None,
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

    fn run(&mut self, event: Event) -> Vec<Response> {
        let message = match &event {
            Event::Message(message) => Some(message.content.trim().to_string()),
            _ => None,
        };
        let outcome = evaluate(&self.game, &self.settings, &self.vars, event, Utc::now());
        for problem in &outcome.errors {
            tracing::error!("Game {:?} failed: {problem}", self.game.name);
        }
        if let Some(problem) = outcome.errors.into_iter().next_back() {
            self.latest_error = Some(RuleError { problem, message });
        }
        self.vars = outcome.vars;
        self.update_named_results();
        outcome.responses
    }
}

#[typetag::serde(name = "Game")]
impl Messager for RunningGame {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        self.run(Event::Message(Rc::new(message.clone())))
    }

    fn configure(
        &mut self,
        config: serde_json::Value,
        guild: &Guild,
    ) -> anyhow::Result<Vec<Response>> {
        let given = serde_json::from_value(config).context("reading the settings")?;
        let old = std::mem::replace(
            &mut self.settings,
            Arc::new(self.game.fill_settings(&given)?),
        );
        let names = self.game.settings.iter().map(|setting| &setting.name);
        let changed: Vec<_> = names
            .filter(|name| self.settings.get(*name) != old.get(*name))
            .cloned()
            .collect();
        Ok(changed
            .iter()
            .flat_map(|setting| self.run(Event::SettingChanged(setting.clone())))
            .collect())
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.run(if active {
            Event::Activated
        } else {
            Event::Deactivated
        })
    }

    fn timer_finished(&mut self, timer: &str) -> Vec<Response> {
        self.run(Event::Timer(timer.to_string()))
    }
}
