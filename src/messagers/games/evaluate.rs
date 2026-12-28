use super::command::{CommandField, bot_command, command_fields};
use super::declarations::Declarations;
use super::definition::{
    Comparison, Condition, ConditionRow, Declared as _, GameDefinition, Join, MessageDetail, Rule,
    RuleAction, Script, Slot, TextPart, Trigger, TriggerKind, text_parts,
};
use super::formula::{Formula, Operation};
use super::script_engine::MAX_RUNNING_TIME;
use super::value::{StoredValues, Type, Value, comparable, emoji, finite};
use crate::bot_command::BotCommand;
use crate::messagers::{
    Action, IncomingMessage, Mention, OutgoingMessage, RepliedTo, Response, countdown,
    delay_from_secs,
};
use anyhow::{Context as _, bail, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use serenity::model::channel::ReactionType;
use serenity::model::id::{RoleId, UserId};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Event {
    Message(Rc<IncomingMessage>),
    Activated,
    Deactivated,
    Timer(String),
    SettingChanged(String),
    DialogueTurn {
        player: Option<UserId>,
        typed: String,
    },
}

impl Event {
    fn sets_off(&self, trigger: &Trigger) -> bool {
        match self {
            Self::Message(_) => trigger.on == TriggerKind::Message,
            Self::Activated => trigger.on == TriggerKind::Activated,
            Self::Deactivated => trigger.on == TriggerKind::Deactivated,
            Self::Timer(name) => trigger.is_for_timer(name),
            Self::SettingChanged(_) => trigger.on == TriggerKind::SettingsChanged,
            Self::DialogueTurn { .. } => false,
        }
    }
}

pub struct Outcome {
    pub vars: StoredValues,
    pub responses: Vec<Response>,
    pub errors: Vec<String>,
}

pub fn evaluate(
    game: &GameDefinition,
    settings: &Arc<StoredValues>,
    vars: &StoredValues,
    event: Event,
    now: DateTime<Utc>,
) -> Outcome {
    let mut outcome = Outcome {
        vars: vars.clone(),
        responses: Vec::new(),
        errors: Vec::new(),
    };
    let Some(trigger) = game.triggers.iter().find(|t| event.sets_off(t)) else {
        return outcome;
    };
    let mut run = RuleRun::new(&game.declarations, settings, vars, event, now);
    for (index, rule) in trigger.rules.iter().enumerate() {
        let holds = run.rule_holds(rule);
        if holds {
            match run.act_all(&rule.actions) {
                Ok(()) => {
                    outcome.vars = std::mem::take(&mut run.vars);
                    outcome.responses = std::mem::take(&mut run.responses);
                }
                Err(e) => run.errors.push(format!("{e:#}")),
            }
        }
        let errors = run.errors.drain(..);
        outcome
            .errors
            .extend(errors.map(|e| format!("{trigger}, rule {}: {e}", index + 1)));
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
    declarations: &Arc<Declarations>,
    settings: &Arc<StoredValues>,
    vars: &StoredValues,
    now: DateTime<Utc>,
) -> BTreeMap<String, NamedResult> {
    let run = RuleRun::new(declarations, settings, vars, Event::Activated, now);
    let result = |formula: &Slot| {
        let ty = declarations.slot_type(formula)?;
        ty.to_json(&run.read(formula, &ty)?)
    };
    declarations
        .named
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

pub fn seconds_since(now: DateTime<Utc>, time: Option<DateTime<Utc>>) -> f64 {
    time.map_or(f64::INFINITY, |time| (now - time).as_seconds_f64())
}

#[derive(Clone)]
pub struct RuleRun {
    pub declarations: Arc<Declarations>,
    settings: Arc<StoredValues>,
    pub event: Event,
    pub now: DateTime<Utc>,
    pub vars: StoredValues,
    pub named: Rc<RefCell<BTreeMap<String, Value>>>,
    pub responses: Vec<Response>,
    pub errors: Vec<String>,
    pub deadline: Instant,
    pub nested_scripts: usize,
    pub script_acts: bool,
}

impl RuleRun {
    pub fn new(
        declarations: &Arc<Declarations>,
        settings: &Arc<StoredValues>,
        vars: &StoredValues,
        event: Event,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            declarations: Arc::clone(declarations),
            settings: Arc::clone(settings),
            event,
            now,
            vars: vars.clone(),
            named: Rc::default(),
            responses: Vec::new(),
            errors: Vec::new(),
            deadline: Instant::now() + MAX_RUNNING_TIME,
            nested_scripts: 0,
            script_acts: false,
        }
    }

    fn rule_holds(&mut self, rule: &Rule) -> bool {
        let mut holds = |condition| self.condition_counts(condition);
        match rule.join {
            Join::All => rule.conditions.iter().all(holds),
            Join::Any => rule.conditions.is_empty() || rule.conditions.iter().any(&mut holds),
        }
    }

    fn condition_counts(&mut self, condition: &Condition) -> bool {
        self.condition_holds(condition).unwrap_or_else(|e| {
            self.errors.push(format!("{e:#}"));
            false
        })
    }

    pub fn condition_holds(&self, condition: &Condition) -> anyhow::Result<bool> {
        match condition {
            Condition::Script { script } => self.script_value(script, &Type::YesNo)?.yes_no(),
            Condition::Row(row) => self.row_holds(row),
        }
    }

    fn row_holds(&self, condition: &ConditionRow) -> anyhow::Result<bool> {
        let left_type = self.declarations.slot_type(&condition.left)?;
        let left = self.read(&condition.left, &left_type)?;
        let right = || {
            let (slot, ty) = condition
                .right
                .as_ref()
                .zip(condition.op.right_type(&left_type))
                .with_context(|| format!("'{}' needs a value to compare with", condition.op))?;
            self.read(slot, &ty)
        };
        let same = if *left_type.single() == Type::Text {
            Value::matches
        } else {
            Value::equals
        };
        let holds = match condition.op {
            Comparison::Equals => left.equals(&right()?),
            Comparison::Matches => left.matches(&right()?),
            Comparison::IsOneOf => right()?.list()?.iter().any(|item| same(&left, item)),
            Comparison::MoreThan => left.number()? > right()?.number()?,
            Comparison::LessThan => left.number()? < right()?.number()?,
            Comparison::Contains => left.contains(&right()?)?,
            Comparison::ContainsAllOf => {
                let items = left.list()?;
                right()?
                    .list()?
                    .iter()
                    .all(|wanted| items.iter().any(|item| same(item, wanted)))
            }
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

    pub fn act_all(&mut self, actions: &[RuleAction]) -> anyhow::Result<()> {
        actions.iter().try_for_each(|action| self.act(action))
    }

    pub fn act(&mut self, action: &RuleAction) -> anyhow::Result<()> {
        match action {
            RuleAction::Send { text, reply, delay } => {
                self.send(self.render(text)?, *reply, delay.as_ref())?;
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
                let responses = countdown(self.read_finite(remaining)?, self.read_finite(total)?);
                let wait = self.read_delay(delay.as_ref())?;
                self.responses
                    .extend(responses.into_iter().map(|response| Response {
                        delay: wait + response.delay,
                        ..response
                    }));
            }
            RuleAction::Command {
                command,
                fields,
                delay,
            } => {
                let read = |field: &CommandField| {
                    let read = |slot: &Slot| match slot {
                        Slot::Value(Json::String(text)) if field.braces => {
                            self.render(text).map(Value::Text)
                        }
                        _ => self.read(slot, &field.ty),
                    };
                    fields.get(field.name).map(read).transpose()
                };
                let command = self
                    .bot_command(command, read)
                    .with_context(|| format!("bot command '{command}'"))?;
                self.respond(Action::Command(command), delay.as_ref())?;
            }
            RuleAction::GiveRole { role, user, delay } => {
                let (role, user) = self.read_role_and_user(role, user)?;
                self.respond(Action::GiveRole { role, user }, delay.as_ref())?;
            }
            RuleAction::RemoveRole { role, user, delay } => {
                let (role, user) = self.read_role_and_user(role, user)?;
                self.respond(Action::RemoveRole { role, user }, delay.as_ref())?;
            }
            RuleAction::If { condition, actions } => {
                if self.condition_counts(condition) {
                    self.act_all(actions)?;
                }
            }
            RuleAction::Set { var, value } => {
                let value = self.read(value, self.declarations.var_type(var)?)?;
                self.write(var, &value)?;
            }
            RuleAction::Increase { var, by } => {
                let current = self.read_var(var)?.number()?;
                let by = self.read(by, &Type::Number)?.number()?;
                self.write(var, &Value::Number(current + by))?;
            }
            RuleAction::Add { var, value } => self.add(var, value)?,
            RuleAction::Remove { var, value } => self.remove(var, value)?,
            RuleAction::Reset { var } => {
                let declared = self.declarations.var(var);
                let initial = declared
                    .with_context(|| format!("there is no var '{var}'"))?
                    .start()?;
                self.write(var, &initial)?;
            }
            RuleAction::StartTimer { timer, seconds } => {
                let start = Action::StartTimer {
                    timer: timer.clone(),
                    length: delay_from_secs(self.read_finite(seconds)?)?,
                };
                self.respond(start, None)?;
            }
            RuleAction::CancelTimer { timer } => {
                self.respond(Action::CancelTimer(timer.clone()), None)?;
            }
            RuleAction::Script { code } => self.act_script(code)?,
            RuleAction::Deactivate {} => self.respond(Action::Activate(false), None)?,
        }
        Ok(())
    }

    pub fn send(
        &mut self,
        content: String,
        reply: bool,
        delay: Option<&Slot>,
    ) -> anyhow::Result<()> {
        let message = OutgoingMessage {
            reply,
            ..OutgoingMessage::text(content)
        };
        self.respond(Action::Message(message), delay)
    }

    fn add(&mut self, var: &str, value: &Slot) -> anyhow::Result<()> {
        let value = self.read(value, self.declarations.item_type(var)?)?;
        let mut items = self.read_var(var)?.list()?;
        if !items.iter().any(|item| item.equals(&value)) {
            items.push(value);
            self.write(var, &Value::List(items))?;
        }
        Ok(())
    }

    fn remove(&mut self, var: &str, value: &Slot) -> anyhow::Result<()> {
        let value = self.read(value, self.declarations.item_type(var)?)?;
        let mut items = self.read_var(var)?.list()?;
        items.retain(|item| !item.equals(&value));
        self.write(var, &Value::List(items))
    }

    pub fn respond(&mut self, action: Action, delay: Option<&Slot>) -> anyhow::Result<()> {
        let delay = self.read_delay(delay)?;
        self.responses.push(Response { action, delay });
        Ok(())
    }

    fn read_delay(&self, delay: Option<&Slot>) -> anyhow::Result<Duration> {
        match delay {
            Some(slot) => delay_from_secs(self.read_finite(slot)?),
            None => Ok(Duration::ZERO),
        }
    }

    pub fn bot_command(
        &self,
        command: &str,
        read: impl Fn(&CommandField) -> anyhow::Result<Option<Value>>,
    ) -> anyhow::Result<BotCommand> {
        let mut values = Map::new();
        for field in command_fields(command).context("there is no such command")? {
            let value = read(&field).with_context(|| format!("field '{}'", field.name))?;
            field.fill(value, &mut values)?;
        }
        bot_command(command, values)
    }

    fn read_finite(&self, slot: &Slot) -> anyhow::Result<f64> {
        finite(self.read(slot, &Type::Number)?.number()?)
    }

    fn read_emoji(&self, slot: &Slot) -> anyhow::Result<ReactionType> {
        emoji(self.read(slot, &Type::Emoji)?.text()?)
    }

    fn read_role_and_user(&self, role: &Slot, user: &Slot) -> anyhow::Result<(RoleId, UserId)> {
        let Value::Role(Some(role)) = self.read(role, &Type::Role)? else {
            bail!("the role is empty");
        };
        let Value::User(Some(user)) = self.read(user, &Type::User)? else {
            bail!("the user is empty");
        };
        Ok((role, user))
    }

    pub fn write(&mut self, var: &str, value: &Value) -> anyhow::Result<()> {
        let ty = self.declarations.var_type(var)?;
        let json = ty.to_json(value).with_context(|| format!("var '{var}'"))?;
        self.vars.insert(var.to_string(), json);
        self.named = Rc::default();
        Ok(())
    }

    fn read_var(&self, name: &str) -> anyhow::Result<Value> {
        let json = self
            .vars
            .get(name)
            .with_context(|| format!("there is no var '{name}'"))?;
        self.declarations.var_type(name)?.parse(json)
    }

    pub fn read(&self, slot: &Slot, expected: &Type) -> anyhow::Result<Value> {
        match slot {
            Slot::Value(json) => expected.parse(json),
            Slot::Setting(name) => {
                let ty = self.declarations.setting(name).map(|setting| &setting.ty);
                ty.zip(self.settings.get(name))
                    .with_context(|| format!("there is no setting '{name}'"))
                    .and_then(|(ty, json)| ty.parse(json))
            }
            Slot::Var(name) => self.read_var(name),
            Slot::Named(name) => {
                if let Some(value) = self.named.borrow().get(name) {
                    return Ok(value.clone());
                }
                let formula = &self.declarations.named_value(name)?.formula;
                let value = self
                    .declarations
                    .slot_type(formula)
                    .and_then(|ty| self.read(formula, &ty))
                    .with_context(|| format!("named value '{name}'"))?;
                self.named.borrow_mut().insert(name.clone(), value.clone());
                Ok(value)
            }
            Slot::Formula(formula) => self.work_out(formula, expected),
            Slot::Script(Script { code, returns }) => self.script_value(code, returns),
            Slot::Now => Ok(Value::Time(Some(self.now))),
            Slot::Message(detail) => self.read_detail(*detail),
        }
    }

    pub fn read_detail(&self, detail: MessageDetail) -> anyhow::Result<Value> {
        Ok(match (detail, &self.event) {
            (MessageDetail::Text, Event::Message(message)) => {
                Value::Text(message.content.trim().to_string())
            }
            (MessageDetail::Author, Event::Message(message)) => {
                Value::User(Some(message.author_id))
            }
            (MessageDetail::Text, Event::DialogueTurn { typed, .. }) => {
                Value::Text(typed.trim().to_string())
            }
            (MessageDetail::Author, Event::DialogueTurn { player, .. }) => Value::User(*player),
            (MessageDetail::Mentions, Event::Message(message)) => Value::List(
                message
                    .mentions
                    .iter()
                    .filter_map(|mention| match mention {
                        Mention::User(id) => Some(Value::User(Some(*id))),
                        Mention::Role(_) | Mention::Channel(_) => None,
                    })
                    .collect(),
            ),
            (MessageDetail::RepliesToBot, Event::Message(message)) => {
                Value::YesNo(message.replied_to == RepliedTo::Bot)
            }
            (MessageDetail::ChangedSetting, Event::SettingChanged(name)) => {
                Value::Text(name.to_string())
            }
            (MessageDetail::ChangedSetting, _) => bail!("'{detail}' needs a settings change"),
            _ => bail!("'{detail}' needs a player's message"),
        })
    }

    fn work_out(&self, formula: &Formula, expected: &Type) -> anyhow::Result<Value> {
        let types = self.declarations.arg_types(formula, Some(expected))?;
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
                Value::Time(time) => seconds_since(self.now, time),
                value => bail!("'{value}' is not a time"),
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

    pub fn render(&self, text: &str) -> anyhow::Result<String> {
        text_parts(text)
            .into_iter()
            .map(|part| match part {
                TextPart::Literal(literal) => Ok(Cow::Borrowed(literal)),
                TextPart::Name(name) => {
                    let slot = self
                        .declarations
                        .slot_named(name)
                        .with_context(|| format!("there is no value '{name}'"))?;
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
