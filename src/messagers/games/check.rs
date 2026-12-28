use super::command::known_fields;
use super::declarations::Declarations;
use super::definition::{
    Comparison, Condition, ConditionRow, Declared, GameDefinition, MessageDetail, NamedValue,
    RuleAction, Slot, TextPart, TriggerKind, text_parts,
};
use super::formula::{Formula, Operation, Reach};
use super::script_engine::check_code;
use super::value::Type;
use crate::messagers::delay_from_secs;
use anyhow::{Context as _, anyhow, bail, ensure};
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, HashMap, HashSet};
use strum::IntoEnumIterator as _;

impl Declarations {
    pub fn check(&self) -> anyhow::Result<HashMap<&str, Reach>> {
        let mut names = HashSet::new();
        for setting in &self.settings {
            setting
                .ty
                .check_setting()
                .and_then(|()| check_declared(setting, &mut names))
                .with_context(|| format!("setting '{}'", setting.name))?;
        }
        for var in &self.vars {
            var.ty
                .check_var()
                .and_then(|()| check_declared(var, &mut names))
                .with_context(|| format!("var '{}'", var.name))?;
        }
        for named in &self.named {
            check_name(&named.name, &mut names)
                .with_context(|| format!("named value '{}'", named.name))?;
        }
        let named_reaches = self.named_reaches()?;
        for named in &self.named {
            let check = RuleCheck {
                declarations: self,
                named_reaches: &named_reaches,
                place: Place::NamedValue,
            };
            check
                .named_value(named)
                .with_context(|| format!("named value '{}'", named.name))?;
        }
        Ok(named_reaches)
    }
}

impl GameDefinition {
    pub fn check(&self) -> anyhow::Result<()> {
        let named_reaches = &self.declarations.check()?;
        for var in &self.declarations.vars {
            ensure!(
                !var.shared,
                "var '{}': only a dialogue can share a var",
                var.name
            );
        }
        for (index, trigger) in self.triggers.iter().enumerate() {
            let on = trigger.on;
            match &trigger.timer {
                Some(timer) if on == TriggerKind::Timer => check_timer(timer),
                None if on == TriggerKind::Timer => Err(anyhow!("the timer's name is missing")),
                Some(_) => Err(anyhow!("only a timer trigger names a timer")),
                None => Ok(()),
            }
            .with_context(|| trigger.to_string())?;
            ensure!(
                self.triggers[..index]
                    .iter()
                    .all(|other| other.on != on || other.timer != trigger.timer),
                "{trigger}: a game can have this trigger only once"
            );
            for (index, rule) in trigger.rules.iter().enumerate() {
                let check = RuleCheck {
                    declarations: &self.declarations,
                    named_reaches,
                    place: Place::Trigger(on),
                };
                check
                    .rule(&rule.conditions, &rule.actions)
                    .with_context(|| format!("{trigger}, rule {}", index + 1))?;
            }
        }
        Ok(())
    }
}

fn check_declared<'a>(
    declared: &'a impl Declared,
    names: &mut HashSet<&'a str>,
) -> anyhow::Result<()> {
    check_name(declared.name(), names)?;
    declared.ty().to_json(&declared.start()?).map(drop)
}

fn check_name<'a>(name: &'a str, names: &mut HashSet<&'a str>) -> anyhow::Result<()> {
    ensure!(!name.contains(['{', '}']), "the name contains a brace");
    ensure!(
        MessageDetail::iter().all(|detail| detail.to_string() != name),
        "the name is taken by a message detail"
    );
    check_unique_name(name, names)
}

pub fn check_unique_name<'a>(name: &'a str, names: &mut HashSet<&'a str>) -> anyhow::Result<()> {
    ensure!(!name.trim().is_empty(), "the name is empty");
    ensure!(name.trim() == name, "the name starts or ends with a space");
    ensure!(names.insert(name), "the name is used twice");
    Ok(())
}

fn check_timer(timer: &str) -> anyhow::Result<()> {
    ensure!(!timer.is_empty(), "the timer's name is empty");
    Ok(())
}

const MAX_IFS: usize = 2;

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    NamedValue,
    Trigger(TriggerKind),
    Dialogue,
}

pub struct RuleCheck<'a> {
    pub declarations: &'a Declarations,
    pub named_reaches: &'a HashMap<&'a str, Reach>,
    pub place: Place,
}

impl RuleCheck<'_> {
    fn named_value(&self, named: &NamedValue) -> anyhow::Result<()> {
        ensure!(
            matches!(named.formula, Slot::Formula(_) | Slot::Script(_)),
            "{} is not a formula",
            named.formula
        );
        self.slot_type(&named.formula).map(drop)
    }

    pub fn rule(&self, conditions: &[Condition], actions: &[RuleAction]) -> anyhow::Result<()> {
        for (index, condition) in conditions.iter().enumerate() {
            self.condition(condition)
                .with_context(|| format!("condition {}", index + 1))?;
        }
        self.actions(actions, 0)
    }

    fn condition(&self, condition: &Condition) -> anyhow::Result<()> {
        let ConditionRow {
            left, op, right, ..
        } = match condition {
            Condition::Script { script } => return check_code(script),
            Condition::Row(row) => row,
        };
        let left_type = self.slot_type(left)?;
        ensure!(op.fits(&left_type), "'{op}' does not fit {left_type}");
        match (right, op.right_type(&left_type)) {
            (Some(right), Some(ty)) => {
                self.expect(right, &ty)?;
                match op {
                    Comparison::Equals => self.typed_left(left, right),
                    _ => Ok(()),
                }
            }
            (None, Some(_)) => bail!("'{op}' needs a value to compare with"),
            (Some(_), None) => bail!("'{op}' takes no value to compare with"),
            (None, None) => Ok(()),
        }
    }

    fn actions(&self, actions: &[RuleAction], ifs: usize) -> anyhow::Result<()> {
        for (index, action) in actions.iter().enumerate() {
            self.action(action, ifs)
                .with_context(|| format!("action {}", index + 1))?;
        }
        Ok(())
    }

    fn action(&self, action: &RuleAction, ifs: usize) -> anyhow::Result<()> {
        if let Some(what) = action.needs_message() {
            self.needs_message(what)?;
        }
        if self.place == Place::Dialogue {
            action.check_for_dialogue()?;
        }
        match action {
            RuleAction::Send { text, delay, .. } => {
                self.message(text)?;
                self.delay(delay.as_ref())
            }
            RuleAction::React { emoji, delay } | RuleAction::Unreact { emoji, delay } => {
                self.expect(emoji, &Type::Emoji)?;
                self.delay(delay.as_ref())
            }
            RuleAction::Countdown {
                remaining,
                total,
                delay,
            } => {
                self.expect(remaining, &Type::Number)?;
                self.expect(total, &Type::Number)?;
                self.delay(delay.as_ref())
            }
            RuleAction::Command {
                command,
                fields,
                delay,
            } => {
                self.command(command, fields)
                    .with_context(|| format!("bot command '{command}'"))?;
                self.delay(delay.as_ref())
            }
            RuleAction::GiveRole { role, user, delay }
            | RuleAction::RemoveRole { role, user, delay } => {
                self.expect(role, &Type::Role)?;
                self.expect(user, &Type::User)?;
                self.delay(delay.as_ref())
            }
            RuleAction::If { condition, actions } => {
                ensure!(ifs < MAX_IFS, "an 'if' can hold one more 'if', no deeper");
                self.condition(condition).context("condition")?;
                self.actions(actions, ifs + 1)
            }
            RuleAction::Set { var, value } => self.set(var, value),
            RuleAction::Add { var, value } | RuleAction::Remove { var, value } => {
                self.expect(value, self.declarations.item_type(var)?)
            }
            RuleAction::Reset { var } => self.declarations.var_type(var).map(drop),
            RuleAction::Increase { var, by } => {
                self.expect(&Slot::Var(var.clone()), &Type::Number)?;
                self.expect(by, &Type::Number)
            }
            RuleAction::StartTimer { timer, seconds } => {
                check_timer(timer)?;
                self.delay(Some(seconds))
            }
            RuleAction::CancelTimer { timer } => check_timer(timer),
            RuleAction::Script { code } => check_code(code),
            RuleAction::Deactivate {} => Ok(()),
        }
    }

    pub fn message(&self, text: &str) -> anyhow::Result<()> {
        ensure!(!text.trim().is_empty(), "the text is empty");
        self.braces(text)
    }

    fn set(&self, var: &str, value: &Slot) -> anyhow::Result<()> {
        let ty = self.declarations.var_type(var)?;
        ensure!(
            !matches!(ty, Type::List(_)),
            "'{var}' is {ty}, not a single value"
        );
        self.expect(value, ty)
    }

    fn command(&self, command: &str, given: &BTreeMap<String, Slot>) -> anyhow::Result<()> {
        let fields = known_fields(command, given.keys().map(String::as_str))?;
        let mut typed = Map::new();
        for field in &fields {
            let slot = given.get(field.name);
            let value = match slot {
                None => None,
                Some(slot) => {
                    let place = || format!("field '{}'", field.name);
                    self.expect(slot, &field.ty).with_context(place)?;
                    let Slot::Value(json) = slot else { continue };
                    if let (true, Json::String(text)) = (field.braces, json) {
                        self.braces(text).with_context(place)?;
                    }
                    Some(field.ty.parse(json)?)
                }
            };
            field.fill(value, &mut typed)?;
        }
        Ok(())
    }

    fn braces(&self, text: &str) -> anyhow::Result<()> {
        for part in text_parts(text) {
            if let TextPart::Name(name) = part {
                let slot = self
                    .declarations
                    .slot_named(name)
                    .with_context(|| format!("there is no value '{name}'"))?;
                self.slot_type(&slot)?;
            }
        }
        Ok(())
    }

    pub fn delay(&self, delay: Option<&Slot>) -> anyhow::Result<()> {
        let Some(slot) = delay else { return Ok(()) };
        self.expect(slot, &Type::Number)?;
        if let Slot::Value(json) = slot {
            delay_from_secs(Type::Number.parse(json)?.number()?)?;
        }
        Ok(())
    }

    fn needs_message(&self, what: &str) -> anyhow::Result<()> {
        ensure!(
            matches!(
                self.place,
                Place::NamedValue | Place::Trigger(TriggerKind::Message)
            ),
            "{what} needs a player's message"
        );
        Ok(())
    }

    fn expect(&self, slot: &Slot, expected: &Type) -> anyhow::Result<()> {
        match slot {
            Slot::Value(json) => return expected.parse_typed(json).map(drop),
            Slot::Formula(formula) if formula.op == Operation::If => {
                return self.formula(slot, formula, Some(expected));
            }
            _ => {}
        }
        let actual = self.slot_type(slot)?;
        if let (Type::List(expected), Type::List(actual)) = (expected, &actual) {
            ensure!(expected == actual, "{slot} holds {actual}, not {expected}");
        }
        ensure!(
            expected.accepts(&actual),
            "{slot} is {actual}, not {expected}"
        );
        Ok(())
    }

    fn slot_type(&self, slot: &Slot) -> anyhow::Result<Type> {
        match slot {
            Slot::Formula(formula) => self.formula(slot, formula, None)?,
            Slot::Script(script) => {
                script.returns.check_var()?;
                check_code(&script.code)?;
            }
            _ => {
                let reach = slot.reach(self.named_reaches)?;
                let needs_message = match self.place {
                    Place::Dialogue => reach.needs_chat_message,
                    Place::NamedValue | Place::Trigger(_) => reach.needs_message,
                };
                if needs_message {
                    self.needs_message(&slot.to_string())?;
                }
                ensure!(
                    !reach.needs_settings_change
                        || matches!(
                            self.place,
                            Place::NamedValue | Place::Trigger(TriggerKind::SettingsChanged)
                        ),
                    "{slot} needs a settings change"
                );
            }
        }
        self.declarations.slot_type(slot)
    }

    fn formula(
        &self,
        slot: &Slot,
        formula: &Formula,
        expected: Option<&Type>,
    ) -> anyhow::Result<()> {
        slot.reach(self.named_reaches)?;
        let types = self.declarations.arg_types(formula, expected)?;
        formula
            .args
            .iter()
            .zip(&types)
            .try_for_each(|(arg, ty)| self.expect(arg, ty))?;
        match (formula.op, formula.args.as_slice()) {
            (Operation::Equals, [left, right]) => self.typed_left(left, right),
            _ => Ok(()),
        }
    }

    fn typed_left(&self, left: &Slot, right: &Slot) -> anyhow::Result<()> {
        match left {
            Slot::Value(_) => self.expect(left, &self.declarations.slot_type(right)?),
            _ => Ok(()),
        }
    }
}
