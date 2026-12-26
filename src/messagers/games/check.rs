use super::definition::{
    Condition, GameDefinition, MessageDetail, Rule, RuleAction, Setting, Slot, TextPart,
    TriggerKind, Var, text_parts,
};
use super::value::{StoredValues, Type};
use anyhow::{Context as _, bail, ensure};
use std::collections::HashSet;
use strum::IntoEnumIterator as _;

impl GameDefinition {
    pub fn check(&self) -> anyhow::Result<()> {
        let mut names = HashSet::new();
        for setting in &self.settings {
            check_name(&setting.name, &mut names)
                .and_then(|()| setting.check())
                .with_context(|| format!("setting '{}'", setting.name))?;
        }
        for var in &self.vars {
            check_name(&var.name, &mut names)
                .and_then(|()| var.check())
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

    /// Fills in the default of each missing setting, and refuses to leave out a guild value.
    pub fn fill_settings(&self, given: &StoredValues) -> anyhow::Result<StoredValues> {
        if let Some(name) = given.keys().find(|name| self.setting(name).is_none()) {
            bail!("there is no setting '{name}'");
        }
        self.settings
            .iter()
            .map(|setting| {
                let value = match given.get(&setting.name) {
                    Some(json) => setting.ty.parse(json),
                    None => setting.default(),
                }
                .and_then(|value| {
                    ensure!(
                        !setting.ty.is_guild_value() || !value.is_empty(),
                        "{} must be filled in",
                        setting.ty.single()
                    );
                    setting.ty.to_json(&value)
                })
                .with_context(|| format!("setting '{}'", setting.name))?;
                Ok((setting.name.clone(), value))
            })
            .collect()
    }
}

impl Setting {
    fn check(&self) -> anyhow::Result<()> {
        self.ty.check_setting()?;
        ensure!(
            self.default.is_none() || self.ty.takes_typed(),
            "{} is filled in on placement, so it has no default",
            self.ty.single()
        );
        self.ty.to_json(&self.default()?).map(drop)
    }
}

impl Var {
    fn check(&self) -> anyhow::Result<()> {
        self.ty.check_var()?;
        ensure!(
            self.initial.is_none() || self.ty.takes_typed(),
            "{} var starts empty, so it has no initial value",
            self.ty.single()
        );
        self.ty.to_json(&self.initial()?).map(drop)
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
        ensure!(op.fits(&left_type), "'{op}' does not fit {left_type}");
        match (right, op.right_type(&left_type)) {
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
                self.expect(emoji, &Type::Emoji)
            }
            RuleAction::Set { var, value } => {
                let ty = self.game.var_type(var)?;
                ensure!(
                    !matches!(ty, Type::List(_)),
                    "'{var}' is {ty}, not a single value"
                );
                self.expect(value, ty)
            }
            RuleAction::Add { var, value } | RuleAction::Remove { var, value } => {
                self.expect(value, self.game.item_type(var)?)
            }
            RuleAction::Reset { var } => self.game.var_type(var).map(drop),
            RuleAction::Increase { var, by } => {
                self.expect(&Slot::Var(var.clone()), &Type::Number)?;
                self.expect(by, &Type::Number)
            }
            RuleAction::Deactivate {} => Ok(()),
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
        if let Slot::Value(json) = slot {
            return expected.parse_typed(json).map(drop);
        }
        let actual = self.slot_type(slot)?;
        ensure!(
            expected.accepts(&actual),
            "{slot} is {actual}, not {expected}"
        );
        Ok(())
    }

    fn slot_type(&self, slot: &Slot) -> anyhow::Result<Type> {
        if matches!(slot, Slot::Message(_)) {
            self.needs_message(&slot.to_string())?;
        }
        self.game.slot_type(slot)
    }
}
