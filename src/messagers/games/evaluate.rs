use super::definition::{
    Comparison, Condition, GameDefinition, Join, MessageDetail, Rule, RuleAction, Slot, TextPart,
    TriggerKind, text_parts,
};
use super::value::{StoredValues, Value, comparable, emoji};
use crate::messagers::{Action, IncomingMessage, MessageContents, OutgoingMessage, Response};
use anyhow::Context as _;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Message(&'a IncomingMessage),
    TurnedOn,
    TurnedOff,
}

impl Event<'_> {
    fn trigger(self) -> TriggerKind {
        match self {
            Self::Message(_) => TriggerKind::Message,
            Self::TurnedOn => TriggerKind::TurnedOn,
            Self::TurnedOff => TriggerKind::TurnedOff,
        }
    }
}

pub struct Outcome {
    pub vars: StoredValues,
    pub responses: Vec<Response>,
    pub errors: Vec<anyhow::Error>,
}

/// Runs the first rule under the event's trigger whose conditions hold. When
/// one of its actions fails, the outcome has the original vars and no responses.
pub fn evaluate(
    game: &GameDefinition,
    settings: &StoredValues,
    vars: &StoredValues,
    event: Event<'_>,
) -> Outcome {
    let on = event.trigger();
    let mut outcome = Outcome {
        vars: vars.clone(),
        responses: Vec::new(),
        errors: Vec::new(),
    };
    let mut run = RuleRun {
        game,
        settings,
        event,
        vars: vars.clone(),
        responses: Vec::new(),
    };
    let rules = game
        .triggers
        .iter()
        .find(|trigger| trigger.on == on)
        .map_or(&[][..], |trigger| &trigger.rules);
    for (index, rule) in rules.iter().enumerate() {
        let place = || format!("{on}, rule {}", index + 1);
        if !run.rule_holds(rule, |e| outcome.errors.push(e.context(place()))) {
            continue;
        }
        match rule.actions.iter().try_for_each(|a| run.act(a)) {
            Ok(()) => {
                outcome.vars = run.vars;
                outcome.responses = run.responses;
            }
            Err(e) => outcome.errors.push(e.context(place())),
        }
        break;
    }
    outcome
}

struct RuleRun<'a> {
    game: &'a GameDefinition,
    settings: &'a StoredValues,
    event: Event<'a>,
    vars: StoredValues,
    responses: Vec<Response>,
}

impl RuleRun<'_> {
    fn rule_holds(&self, rule: &Rule, mut failed: impl FnMut(anyhow::Error)) -> bool {
        let mut holds = |condition| {
            self.condition_holds(condition).unwrap_or_else(|e| {
                failed(e);
                false
            })
        };
        match rule.join {
            Join::All => rule.conditions.iter().all(holds),
            Join::Any => rule.conditions.is_empty() || rule.conditions.iter().any(&mut holds),
        }
    }

    fn condition_holds(&self, condition: &Condition) -> anyhow::Result<bool> {
        let left = self.read(&condition.left)?;
        let right = || {
            let slot = condition
                .right
                .as_ref()
                .with_context(|| format!("'{}' needs a value to compare with", condition.op))?;
            self.read(slot)
        };
        let holds = match condition.op {
            Comparison::Equals => left.equals(&right()?),
            Comparison::MoreThan => left.number()? > right()?.number()?,
            Comparison::LessThan => left.number()? < right()?.number()?,
            Comparison::Contains => {
                comparable(left.text()?).contains(&comparable(right()?.text()?))
            }
            Comparison::IsOneLetter => {
                let mut chars = left.text()?.trim().chars();
                chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
            }
            Comparison::IsYes => left.yes_no()?,
            Comparison::IsEmpty => left.text()?.trim().is_empty(),
        };
        Ok(holds != condition.not)
    }

    fn act(&mut self, action: &RuleAction) -> anyhow::Result<()> {
        match action {
            RuleAction::Send { text, reply } => {
                let content = self.render(text)?;
                self.respond(Action::Message(OutgoingMessage {
                    contents: MessageContents {
                        content,
                        ..MessageContents::default()
                    },
                    reply: *reply,
                    ..OutgoingMessage::default()
                }));
            }
            RuleAction::React { emoji: slot } => {
                let reaction = emoji(self.read(slot)?.text()?)?;
                self.respond(Action::AddReaction(reaction));
            }
            RuleAction::Set { var, value } => {
                let value = self.read(value)?;
                self.write(var, &value)?;
            }
            RuleAction::Increase { var, by } => {
                let current = self.read(&Slot::Var(var.clone()))?.number()?;
                let by = self.read(by)?.number()?;
                self.write(var, &Value::Number(current + by))?;
            }
            RuleAction::TurnOff {} => self.respond(Action::Activate(false)),
        }
        Ok(())
    }

    fn respond(&mut self, action: Action) {
        self.responses.push(Response::immediate(action));
    }

    fn write(&mut self, var: &str, value: &Value) -> anyhow::Result<()> {
        let json = value.to_json().with_context(|| format!("var '{var}'"))?;
        self.vars.insert(var.to_string(), json);
        Ok(())
    }

    fn read(&self, slot: &Slot) -> anyhow::Result<Value> {
        match slot {
            Slot::Value(json) => Value::typed(json),
            Slot::Setting(name) => {
                let ty = self.game.setting(name).map(|setting| &setting.ty);
                ty.zip(self.settings.get(name))
                    .with_context(|| format!("there is no setting '{name}'"))
                    .and_then(|(ty, json)| ty.parse(json))
            }
            Slot::Var(name) => {
                let ty = self.game.var(name).map(|var| &var.ty);
                ty.zip(self.vars.get(name))
                    .with_context(|| format!("there is no var '{name}'"))
                    .and_then(|(ty, json)| ty.parse(json))
            }
            Slot::Message(detail) => {
                let Event::Message(message) = self.event else {
                    anyhow::bail!("'{detail}' needs a player's message");
                };
                Ok(match detail {
                    MessageDetail::Text => Value::Text(message.content.clone()),
                })
            }
        }
    }

    fn render(&self, text: &str) -> anyhow::Result<String> {
        text_parts(text)
            .into_iter()
            .map(|part| match part {
                TextPart::Literal(literal) => Ok(Cow::Borrowed(literal)),
                TextPart::Name(name) => {
                    let slot = self
                        .game
                        .slot_named(name)
                        .with_context(|| format!("there is no game value '{name}'"))?;
                    Ok(Cow::Owned(self.read(&slot)?.to_string()))
                }
            })
            .collect()
    }
}
