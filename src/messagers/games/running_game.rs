use super::definition::{Declared, GameDefinition, find};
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
    settings: Arc<StoredValues>,
    vars: StoredValues,
    named_results: BTreeMap<String, NamedResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_error: Option<RuleError>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleError {
    pub problem: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl RunningGame {
    pub fn new(game: GameDefinition, settings: &StoredValues) -> anyhow::Result<Self> {
        let mut running = Self {
            settings: Arc::new(game.declarations.fill_settings(settings)?),
            vars: game.declarations.initial_vars()?,
            game: Arc::new(game),
            latest_error: None,
            named_results: BTreeMap::new(),
        };
        running.update_named_results();
        Ok(running)
    }

    fn update_named_results(&mut self) {
        let declarations = &self.game.declarations;
        self.named_results = named_results(declarations, &self.settings, &self.vars, Utc::now());
    }

    pub fn check_guild(&self, guild: &Guild) -> anyhow::Result<()> {
        self.game.declarations.check_guild(&self.settings, guild)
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

pub fn kept_values<T: Declared>(
    declared: &[T],
    old: &[T],
    stored: &StoredValues,
) -> anyhow::Result<StoredValues> {
    declared
        .iter()
        .map(|item| {
            let (name, ty) = (item.name(), item.ty());
            let same_kind = find(old, name).is_some_and(|old| old.ty().same_kind(ty));
            let value = match stored.get(name) {
                Some(json) if same_kind && ty.parse(json).is_ok() => json.clone(),
                _ => ty.to_json(&item.start()?)?,
            };
            Ok((name.to_string(), value))
        })
        .collect()
}

#[typetag::serde(name = "Game")]
impl Messager for RunningGame {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        self.run(Event::Message(Rc::new(message.clone())))
    }

    fn game_name(&self) -> Option<&str> {
        Some(&self.game.name)
    }

    fn update_game(&mut self, game: Arc<GameDefinition>) -> anyhow::Result<()> {
        let (new, old) = (&game.declarations, &self.game.declarations);
        let settings = kept_values(&new.settings, &old.settings, &self.settings)?;
        self.vars = kept_values(&new.vars, &old.vars, &self.vars)?;
        self.settings = Arc::new(settings);
        self.game = game;
        self.update_named_results();
        Ok(())
    }

    fn configure(
        &mut self,
        config: serde_json::Value,
        guild: &Guild,
        _active: bool,
    ) -> anyhow::Result<Vec<Response>> {
        let given = serde_json::from_value(config).context("reading the settings")?;
        let declarations = &self.game.declarations;
        let settings = declarations.fill_settings(&given)?;
        declarations.check_guild(&settings, guild)?;
        let old = std::mem::replace(&mut self.settings, Arc::new(settings));
        let names = declarations.settings.iter().map(|setting| &setting.name);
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

    fn triggered(&mut self, trigger: &str) -> Vec<Response> {
        self.run(Event::Triggered(trigger.to_string()))
    }
}
