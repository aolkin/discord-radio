use super::definition::GameDefinition;
use super::evaluate::{Event, evaluate};
use super::value::StoredValues;
use crate::messagers::{IncomingMessage, Messager, Response};
use anyhow::Context as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serenity::model::guild::Guild;
use serenity::model::id::UserId;
use std::collections::BTreeSet;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunningGame {
    game: GameDefinition,
    settings: StoredValues,
    vars: StoredValues,
}

impl RunningGame {
    pub fn new(game: GameDefinition, settings: &StoredValues) -> anyhow::Result<Self> {
        Ok(Self {
            settings: game.fill_settings(settings)?,
            vars: game.initial_vars()?,
            game,
        })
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
        outcome.responses
    }
}

#[typetag::serde(name = "Game")]
impl Messager for RunningGame {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        self.run(Event::Message(message))
    }

    fn configure(&mut self, config: serde_json::Value) -> anyhow::Result<Vec<Response>> {
        let given = serde_json::from_value(config).context("reading the settings")?;
        self.settings = self.game.fill_settings(&given)?;
        Ok(Vec::new())
    }

    fn users(&self) -> BTreeSet<UserId> {
        self.game
            .vars
            .iter()
            .filter_map(|var| var.ty.parse(self.vars.get(&var.name)?).ok())
            .flat_map(|value| value.users())
            .collect()
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.run(if active {
            Event::Activated
        } else {
            Event::Deactivated
        })
    }
}
