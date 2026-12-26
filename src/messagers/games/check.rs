use super::definition::{
    Comparison, Condition, GameDefinition, MessageDetail, Rule, RuleAction, Slot, TextPart,
    TriggerKind, text_parts,
};
use super::value::{StoredValues, Type, Value, standard_emoji};
use anyhow::{Context as _, bail, ensure};
use std::collections::HashSet;
use strum::IntoEnumIterator as _;

impl GameDefinition {
    /// Finds the first problem that would stop the game from running as written.
    pub fn check(&self) -> anyhow::Result<()> {
        let mut names = HashSet::new();
        for setting in &self.settings {
            check_name(&setting.name, &mut names)
                .and_then(|()| setting.default().map(drop))
                .with_context(|| format!("setting '{}'", setting.name))?;
        }
        for var in &self.vars {
            check_name(&var.name, &mut names)
                .and_then(|()| var.initial().map(drop))
                .with_context(|| format!("var '{}'", var.name))?;
        }
        for (index, trigger) in self.triggers.iter().enumerate() {
            let on = trigger.on;
            ensure!(
                self.triggers[..index].iter().all(|other| other.on != on),
                "{on}: a game can have this trigger only once"
            );
            for (index, rule) in trigger.rules.iter().enumerate() {
                RuleCheck { game: self, on }
                    .rule(rule)
                    .with_context(|| format!("{on}, rule {}", index + 1))?;
            }
        }
        Ok(())
    }

    /// Fills in the default of each missing setting.
    pub fn fill_settings(&self, given: &StoredValues) -> anyhow::Result<StoredValues> {
        if let Some(name) = given.keys().find(|name| self.setting(name).is_none()) {
            bail!("there is no setting '{name}'");
        }
        self.settings
            .iter()
            .map(|setting| {
                let value = match given.get(&setting.name) {
                    Some(json) => setting.ty.parse(json).and_then(|value| value.to_json()),
                    None => setting.default(),
                }
                .with_context(|| format!("setting '{}'", setting.name))?;
                Ok((setting.name.clone(), value))
            })
            .collect()
    }
}

fn check_name<'a>(name: &'a str, names: &mut HashSet<&'a str>) -> anyhow::Result<()> {
    ensure!(!name.trim().is_empty(), "the name is empty");
    ensure!(name.trim() == name, "the name starts or ends with a space");
    ensure!(!name.contains(['{', '}']), "the name contains a brace");
    ensure!(
        MessageDetail::iter().all(|detail| detail.to_string() != name),
        "the name is taken by a message detail"
    );
    ensure!(names.insert(name), "the name is used twice");
    Ok(())
}

struct RuleCheck<'a> {
    game: &'a GameDefinition,
    on: TriggerKind,
}

impl RuleCheck<'_> {
    fn rule(&self, rule: &Rule) -> anyhow::Result<()> {
        rule.conditions.iter().try_for_each(|c| self.condition(c))?;
        rule.actions.iter().try_for_each(|a| self.action(a))
    }

    fn condition(&self, condition: &Condition) -> anyhow::Result<()> {
        let Condition {
            left, op, right, ..
        } = condition;
        let left_type = self.slot_type(left)?;
        let right_type = match op {
            Comparison::Equals => Some(left_type),
            Comparison::MoreThan | Comparison::LessThan => {
                self.expect(left, &Type::Number)?;
                Some(Type::Number)
            }
            Comparison::Contains => {
                self.expect(left, &Type::Text)?;
                Some(Type::Text)
            }
            Comparison::IsOneLetter | Comparison::IsEmpty => {
                self.expect(left, &Type::Text)?;
                None
            }
            Comparison::IsYes => {
                self.expect(left, &Type::YesNo)?;
                None
            }
        };
        match (right, right_type) {
            (Some(right), Some(ty)) => self.expect(right, &ty),
            (None, Some(_)) => bail!("'{op}' needs a value to compare with"),
            (Some(_), None) => bail!("'{op}' takes no value to compare with"),
            (None, None) => Ok(()),
        }
    }

    fn action(&self, action: &RuleAction) -> anyhow::Result<()> {
        match action {
            RuleAction::Send { text, reply } => {
                if *reply {
                    self.needs_message("a reply")?;
                }
                for part in text_parts(text) {
                    if let TextPart::Name(name) = part {
                        let slot = self
                            .game
                            .slot_named(name)
                            .with_context(|| format!("there is no game value '{name}'"))?;
                        self.slot_type(&slot)?;
                    }
                }
                Ok(())
            }
            RuleAction::React { emoji } => {
                self.needs_message("a reaction")?;
                self.expect(emoji, &Type::Text)?;
                if let Slot::Value(json) = emoji {
                    standard_emoji(Value::typed(json)?.text()?)?;
                }
                Ok(())
            }
            RuleAction::Set { var, value } => self.expect(value, &self.var_type(var)?),
            RuleAction::Increase { var, by } => {
                self.expect(&Slot::Var(var.clone()), &Type::Number)?;
                self.expect(by, &Type::Number)
            }
            RuleAction::TurnOff {} => Ok(()),
        }
    }

    fn needs_message(&self, what: &str) -> anyhow::Result<()> {
        ensure!(
            self.on == TriggerKind::Message,
            "{what} needs a player's message"
        );
        Ok(())
    }

    fn expect(&self, slot: &Slot, expected: &Type) -> anyhow::Result<()> {
        let actual = self.slot_type(slot)?;
        ensure!(
            expected.accepts(&actual),
            "{slot} is {actual}, not {expected}"
        );
        Ok(())
    }

    fn slot_type(&self, slot: &Slot) -> anyhow::Result<Type> {
        match slot {
            Slot::Value(json) => Ok(Value::typed(json)?.type_of()),
            Slot::Setting(name) => self
                .game
                .setting(name)
                .map(|setting| setting.ty.clone())
                .with_context(|| format!("there is no setting '{name}'")),
            Slot::Var(name) => self.var_type(name),
            Slot::Message(detail) => {
                self.needs_message(&slot.to_string())?;
                Ok(detail.ty())
            }
        }
    }

    fn var_type(&self, name: &str) -> anyhow::Result<Type> {
        self.game
            .var(name)
            .map(|var| var.ty.clone())
            .with_context(|| format!("there is no var '{name}'"))
    }
}
