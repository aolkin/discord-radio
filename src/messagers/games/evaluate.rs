use super::command::{bot_command, command_fields};
use super::definition::{
    Comparison, Condition, Declared as _, GameDefinition, Join, MessageDetail, Rule, RuleAction,
    Slot, TextPart, TriggerKind, text_parts,
};
use super::formula::{Formula, Operation};
use super::value::{StoredValues, Type, Value, comparable, emoji, finite};
use crate::bot_command::BotCommand;
use crate::messagers::{
    Action, Countdown, IncomingMessage, Mention, MessageContents, OutgoingMessage, RepliedTo,
    Response, delay_from_secs,
};
use anyhow::{Context as _, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use serenity::constants::MESSAGE_CODE_LIMIT;
use serenity::model::channel::ReactionType;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::Duration;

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
    let mut run = RuleRun::new(game, settings, vars, event, now);
    let rules = game
        .triggers
        .iter()
        .find(|trigger| trigger.on == on)
        .map_or(&[][..], |trigger| &trigger.rules);
    for (index, rule) in rules.iter().enumerate() {
        let holds = run.rule_holds(rule);
        if holds {
            match run.act_all(&rule.actions) {
                Ok(()) => {
                    outcome.vars = std::mem::take(&mut run.vars);
                    outcome.responses = std::mem::take(&mut run.responses);
                }
                Err(e) => run.errors.push(e),
            }
        }
        let place = || format!("{on}, rule {}", index + 1);
        let errors = run.errors.drain(..).map(|e| e.context(place()));
        outcome.errors.extend(errors);
        if holds {
            break;
        }
    }
    outcome
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedResult {
    Value(Json),
    Problem(String),
}

pub fn named_results(
    game: &GameDefinition,
    settings: &StoredValues,
    vars: &StoredValues,
    now: DateTime<Utc>,
) -> BTreeMap<String, NamedResult> {
    let run = RuleRun::new(game, settings, vars, Event::Activated, now);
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

fn check_length(message: &str) -> anyhow::Result<()> {
    let length = message.chars().count();
    ensure!(
        length <= MESSAGE_CODE_LIMIT,
        "the message has {length} characters, more than Discord's limit of {MESSAGE_CODE_LIMIT}"
    );
    Ok(())
}

struct RuleRun<'a> {
    game: &'a GameDefinition,
    settings: &'a StoredValues,
    event: Event<'a>,
    now: DateTime<Utc>,
    vars: StoredValues,
    responses: Vec<Response>,
    /// Why conditions that count as false because of an error failed.
    errors: Vec<anyhow::Error>,
}

impl<'a> RuleRun<'a> {
    fn new(
        game: &'a GameDefinition,
        settings: &'a StoredValues,
        vars: &StoredValues,
        event: Event<'a>,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            game,
            settings,
            event,
            now,
            vars: vars.clone(),
            responses: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn rule_holds(&mut self, rule: &Rule) -> bool {
        let mut holds = |condition| self.condition_counts(condition);
        match rule.join {
            Join::All => rule.conditions.iter().all(holds),
            Join::Any => rule.conditions.is_empty() || rule.conditions.iter().any(&mut holds),
        }
    }

    /// Whether the condition holds. One that fails counts as false, even with "not".
    fn condition_counts(&mut self, condition: &Condition) -> bool {
        self.condition_holds(condition).unwrap_or_else(|e| {
            self.errors.push(e);
            false
        })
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

    fn act_all(&mut self, actions: &[RuleAction]) -> anyhow::Result<()> {
        actions.iter().try_for_each(|action| self.act(action))
    }

    fn act(&mut self, action: &RuleAction) -> anyhow::Result<()> {
        match action {
            RuleAction::Send { text, reply, delay } => {
                let content = self.render(text)?;
                check_length(&content)?;
                if !content.trim().is_empty() {
                    let message = OutgoingMessage {
                        contents: MessageContents {
                            content,
                            ..MessageContents::default()
                        },
                        reply: *reply,
                        ..OutgoingMessage::default()
                    };
                    self.respond(Action::Message(message), delay.as_ref())?;
                }
            }
            RuleAction::React { emoji, delay } => {
                let reaction = self.read_emoji(emoji)?;
                self.respond(Action::AddReaction(reaction), delay.as_ref())?;
            }
            RuleAction::Unreact { emoji, delay } => {
                let reaction = self.read_emoji(emoji)?;
                self.respond(Action::RemoveReaction(reaction), delay.as_ref())?;
            }
            RuleAction::Countdown {
                remaining,
                total,
                delay,
            } => {
                let countdown = Countdown {
                    remaining: self.read_finite(remaining)?,
                    total: self.read_finite(total)?,
                };
                self.respond(Action::Countdown(countdown), delay.as_ref())?;
            }
            RuleAction::Command {
                command,
                fields,
                delay,
            } => {
                let command = self
                    .bot_command(command, fields)
                    .with_context(|| format!("bot command '{command}'"))?;
                self.respond(Action::Command(command), delay.as_ref())?;
            }
            RuleAction::If { condition, actions } => {
                if self.condition_counts(condition) {
                    self.act_all(actions)?;
                }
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
            RuleAction::Deactivate {} => self.respond(Action::Activate(false), None)?,
        }
        Ok(())
    }

    fn respond(&mut self, action: Action, delay: Option<&Slot>) -> anyhow::Result<()> {
        let delay = match delay {
            Some(slot) => delay_from_secs(self.read_finite(slot)?)?,
            None => Duration::ZERO,
        };
        self.responses.push(Response { action, delay });
        Ok(())
    }

    fn bot_command(
        &self,
        command: &str,
        given: &BTreeMap<String, Slot>,
    ) -> anyhow::Result<BotCommand> {
        let mut values = Map::new();
        for field in command_fields(command).context("there is no such command")? {
            let value = given
                .get(field.name)
                .map(|slot| match slot {
                    Slot::Value(Json::String(text)) if field.braces => {
                        self.render(text).map(Value::Text)
                    }
                    _ => self.read(slot, &field.ty),
                })
                .transpose()
                .with_context(|| format!("field '{}'", field.name))?;
            field.fill(value, &mut values)?;
        }
        let command = bot_command(command, values)?;
        if let BotCommand::SendMessage(request) = &command {
            check_length(&request.content)?;
        }
        Ok(command)
    }

    fn read_finite(&self, slot: &Slot) -> anyhow::Result<f64> {
        finite(self.read(slot, &Type::Number)?.number()?)
    }

    fn read_emoji(&self, slot: &Slot) -> anyhow::Result<ReactionType> {
        emoji(self.read(slot, &Type::Emoji)?.text()?)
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
                    MessageDetail::Author => Value::User(Some(message.author_id)),
                    MessageDetail::Mentions => Value::List(
                        message
                            .mentions
                            .iter()
                            .filter_map(|mention| match mention {
                                Mention::User(id) => Some(Value::User(Some(*id))),
                                Mention::Role(_) | Mention::Channel(_) => None,
                            })
                            .collect(),
                    ),
                    MessageDetail::RepliesToBot => {
                        Value::YesNo(message.replied_to == RepliedTo::Bot)
                    }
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
