use super::definition::{
    Comparison, Condition, Declared as _, GameDefinition, Join, MessageDetail, Rule, RuleAction,
    Slot, TextPart, TriggerKind, text_parts,
};
use super::formula::{Formula, Operation};
use super::value::{StoredValues, Type, Value, comparable, emoji, finite};
use crate::messagers::{Action, IncomingMessage, MessageContents, OutgoingMessage, Response};
use anyhow::{Context as _, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Message(&'a IncomingMessage),
    Activated,
    Deactivated,
}

impl Event<'_> {
    fn trigger(self) -> TriggerKind {
        match self {
            Self::Message(_) => TriggerKind::Message,
            Self::Activated => TriggerKind::Activated,
            Self::Deactivated => TriggerKind::Deactivated,
        }
    }
}

pub struct Outcome {
    pub vars: StoredValues,
    pub responses: Vec<Response>,
    pub errors: Vec<anyhow::Error>,
}

pub fn evaluate(
    game: &GameDefinition,
    settings: &StoredValues,
    vars: &StoredValues,
    event: Event<'_>,
    now: DateTime<Utc>,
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
        now,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedResult {
    Value(Json),
    /// Why the named value has no value now.
    Problem(String),
}

/// Works out every named value as it is now, outside of any event.
pub fn named_results(
    game: &GameDefinition,
    settings: &StoredValues,
    vars: &StoredValues,
    now: DateTime<Utc>,
) -> BTreeMap<String, NamedResult> {
    let run = RuleRun {
        game,
        settings,
        event: Event::Activated,
        now,
        vars: vars.clone(),
        responses: Vec::new(),
    };
    let result = |formula: &Slot| {
        let ty = game.slot_type(formula)?;
        ty.to_json(&run.read(formula, &ty)?)
    };
    game.named
        .iter()
        .map(|named| {
            let result = result(&named.formula).map_or_else(
                |e| NamedResult::Problem(format!("{e:#}")),
                NamedResult::Value,
            );
            (named.name.clone(), result)
        })
        .collect()
}

struct RuleRun<'a> {
    game: &'a GameDefinition,
    settings: &'a StoredValues,
    event: Event<'a>,
    now: DateTime<Utc>,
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
        let left_type = self.game.slot_type(&condition.left)?;
        let left = self.read(&condition.left, &left_type)?;
        let right = || {
            let (slot, ty) = condition
                .right
                .as_ref()
                .zip(condition.op.right_type(&left_type))
                .with_context(|| format!("'{}' needs a value to compare with", condition.op))?;
            self.read(slot, &ty)
        };
        let holds = match condition.op {
            Comparison::Equals => left.equals(&right()?),
            Comparison::MoreThan => left.number()? > right()?.number()?,
            Comparison::LessThan => left.number()? < right()?.number()?,
            Comparison::Contains => left.contains(&right()?)?,
            Comparison::IsOneLetter => {
                let mut chars = left.text()?.trim().chars();
                chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
            }
            Comparison::IsYes => left.yes_no()?,
            Comparison::IsNo => !left.yes_no()?,
            Comparison::IsEmpty => left.is_empty(),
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
                let reaction = emoji(self.read(slot, &Type::Emoji)?.text()?)?;
                self.respond(Action::AddReaction(reaction));
            }
            RuleAction::Set { var, value } => {
                let value = self.read(value, self.game.var_type(var)?)?;
                self.write(var, &value)?;
            }
            RuleAction::Increase { var, by } => {
                let current = self.read_var(var)?.number()?;
                let by = self.read(by, &Type::Number)?.number()?;
                self.write(var, &Value::Number(current + by))?;
            }
            RuleAction::Add { var, value } => {
                let value = self.read(value, self.game.item_type(var)?)?;
                let mut items = self.read_var(var)?.list()?;
                if !items.iter().any(|item| item.equals(&value)) {
                    items.push(value);
                    self.write(var, &Value::List(items))?;
                }
            }
            RuleAction::Remove { var, value } => {
                let value = self.read(value, self.game.item_type(var)?)?;
                let mut items = self.read_var(var)?.list()?;
                items.retain(|item| !item.equals(&value));
                self.write(var, &Value::List(items))?;
            }
            RuleAction::Reset { var } => {
                let declared = self.game.var(var);
                let initial = declared
                    .with_context(|| format!("there is no var '{var}'"))?
                    .start()?;
                self.write(var, &initial)?;
            }
            RuleAction::Deactivate {} => self.respond(Action::Activate(false)),
        }
        Ok(())
    }

    fn respond(&mut self, action: Action) {
        self.responses.push(Response::immediate(action));
    }

    fn write(&mut self, var: &str, value: &Value) -> anyhow::Result<()> {
        let ty = self.game.var_type(var)?;
        let json = ty.to_json(value).with_context(|| format!("var '{var}'"))?;
        self.vars.insert(var.to_string(), json);
        Ok(())
    }

    fn read_var(&self, name: &str) -> anyhow::Result<Value> {
        let json = self
            .vars
            .get(name)
            .with_context(|| format!("there is no var '{name}'"))?;
        self.game.var_type(name)?.parse(json)
    }

    /// Reads the slot. The `expected` type is that of a typed value, which does not say its own.
    fn read(&self, slot: &Slot, expected: &Type) -> anyhow::Result<Value> {
        match slot {
            Slot::Value(json) => expected.parse(json),
            Slot::Setting(name) => {
                let ty = self.game.setting(name).map(|setting| &setting.ty);
                ty.zip(self.settings.get(name))
                    .with_context(|| format!("there is no setting '{name}'"))
                    .and_then(|(ty, json)| ty.parse(json))
            }
            Slot::Var(name) => self.read_var(name),
            Slot::Named(name) => {
                let formula = &self.game.named_value(name)?.formula;
                self.game
                    .slot_type(formula)
                    .and_then(|ty| self.read(formula, &ty))
                    .with_context(|| format!("named value '{name}'"))
            }
            Slot::Formula(formula) => self.work_out(formula, expected),
            Slot::Now => Ok(Value::Time(Some(self.now))),
            Slot::Message(detail) => {
                let Event::Message(message) = self.event else {
                    anyhow::bail!("'{detail}' needs a player's message");
                };
                Ok(match detail {
                    MessageDetail::Text => Value::Text(message.content.trim().to_string()),
                })
            }
        }
    }

    fn work_out(&self, formula: &Formula, expected: &Type) -> anyhow::Result<Value> {
        let types = self.game.arg_types(formula, Some(expected))?;
        let arg = |index: usize| self.read(&formula.args[index], &types[index]);
        let number = |index| arg(index)?.number();
        let result = match formula.op {
            Operation::Count => Value::Number(arg(0)?.list()?.len() as f64),
            Operation::Lower => Value::Text(comparable(arg(0)?.text()?)),
            Operation::Equals => Value::YesNo(arg(0)?.equals(&arg(1)?)),
            Operation::Contains => Value::YesNo(arg(0)?.contains(&arg(1)?)?),
            Operation::Plus => Value::Number(number(0)? + number(1)?),
            Operation::Minus => Value::Number(number(0)? - number(1)?),
            Operation::Times => Value::Number(number(0)? * number(1)?),
            Operation::Divide => {
                let divisor = number(1)?;
                ensure!(divisor != 0.0, "a number is divided by zero");
                Value::Number(number(0)? / divisor)
            }
            Operation::SecondsSince => Value::Number(match arg(0)? {
                Value::Time(Some(time)) => (self.now - time).as_seconds_f64(),
                _ => f64::INFINITY,
            }),
            Operation::Item => {
                let position = number(0)?;
                let items = arg(1)?.list()?;
                (1..)
                    .zip(items)
                    .find(|(count, _)| f64::from(*count) == position)
                    .map(|(_, item)| item)
                    .with_context(|| format!("the list has no item {}", Value::Number(position)))?
            }
            Operation::If => arg(if arg(0)?.yes_no()? { 1 } else { 2 })?,
        };
        ensure!(
            !matches!(result, Value::Number(number) if number.is_nan()),
            "'{}' has no result for infinite numbers",
            formula.op
        );
        Ok(result)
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
                    let value = self.read(&slot, &Type::Text)?;
                    if let Value::Number(number) = value {
                        finite(number).with_context(|| slot.to_string())?;
                    }
                    Ok(Cow::Owned(value.to_string()))
                }
            })
            .collect()
    }
}
