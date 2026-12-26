use super::definition::GameDefinition;
use super::evaluate::{Event, evaluate};
use super::value::StoredValues;
use crate::messagers::{IncomingMessage, Messager, Response};
use anyhow::Context as _;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunningGame {
    game: GameDefinition,
    #[serde(default)]
    settings: StoredValues,
    #[serde(default)]
    vars: StoredValues,
}

impl RunningGame {
    fn run(&mut self, event: Event<'_>) -> Vec<Response> {
        let outcome = evaluate(&self.game, &self.settings, &self.vars, event);
        for error in outcome.errors {
            tracing::error!("Game {:?} failed: {error:#}", self.game.name);
        }
        self.vars = outcome.vars;
        outcome.responses
    }
}

#[typetag::serde(name = "Game")]
impl Messager for RunningGame {
    fn place(&mut self) -> anyhow::Result<()> {
        self.game.check()?;
        self.settings = self.game.fill_settings(&self.settings)?;
        self.vars = self.game.initial_vars()?;
        Ok(())
    }

    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        self.run(Event::Message(message))
    }

    fn configure(&mut self, config: serde_json::Value) -> anyhow::Result<Vec<Response>> {
        let given = serde_json::from_value(config).context("reading the settings")?;
        self.settings = self.game.fill_settings(&given)?;
        Ok(Vec::new())
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.run(if active {
            Event::TurnedOn
        } else {
            Event::TurnedOff
        })
    }
}
