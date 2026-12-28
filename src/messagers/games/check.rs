use super::definition::{
    Condition, Declared, GameDefinition, MessageDetail, NamedValue, Rule, RuleAction, Slot,
    TextPart, TriggerKind, text_parts,
};
use super::formula::{Formula, Operation, Reach};
use super::value::{StoredValues, Type};
use anyhow::{Context as _, bail, ensure};
use serenity::model::guild::Guild;
use std::collections::{HashMap, HashSet};
use strum::IntoEnumIterator as _;

impl GameDefinition {
    pub fn check(&self) -> anyhow::Result<()> {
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
        let named_reaches = &self.named_reaches()?;
        for named in &self.named {
            let check = RuleCheck {
                game: self,
                named_reaches,
                on: TriggerKind::Message,
            };
            check
                .named_value(named)
                .with_context(|| format!("named value '{}'", named.name))?;
        }
        for (index, trigger) in self.triggers.iter().enumerate() {
            let on = trigger.on;
            ensure!(
                self.triggers[..index].iter().all(|other| other.on != on),
                "{on}: a game can have this trigger only once"
            );
            for (index, rule) in trigger.rules.iter().enumerate() {
                let check = RuleCheck {
                    game: self,
                    named_reaches,
                    on,
                };
                check
                    .rule(rule)
                    .with_context(|| format!("{on}, rule {}", index + 1))?;
            }
        }
        Ok(())
    }

    pub fn fill_settings(&self, given: &StoredValues) -> anyhow::Result<StoredValues> {
        if let Some(name) = given.keys().find(|name| self.setting(name).is_none()) {
            bail!("there is no setting '{name}'");
        }
        self.settings
            .iter()
            .map(|setting| {
                let value = match given.get(&setting.name) {
                    Some(json) => setting.ty.parse(json),
                    None => setting.start(),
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

    pub fn check_guild(&self, settings: &StoredValues, guild: &Guild) -> anyhow::Result<()> {
        for setting in &self.settings {
            setting
                .ty
                .parse(&settings[&setting.name])
                .and_then(|value| setting.ty.check_guild(&value, guild))
                .with_context(|| format!("setting '{}'", setting.name))?;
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
    named_reaches: &'a HashMap<&'a str, Reach>,
    on: TriggerKind,
}

impl RuleCheck<'_> {
    fn named_value(&self, named: &NamedValue) -> anyhow::Result<()> {
        ensure!(
            matches!(named.formula, Slot::Formula(_)),
            "{} is not a formula",
            named.formula
        );
        self.slot_type(&named.formula).map(drop)
    }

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
            _ if slot.reach(self.named_reaches)?.needs_message => {
                self.needs_message(&slot.to_string())?;
            }
            _ => {}
        }
        self.game.slot_type(slot)
    }

    fn formula(
        &self,
        slot: &Slot,
        formula: &Formula,
        expected: Option<&Type>,
    ) -> anyhow::Result<()> {
        slot.reach(self.named_reaches)?;
        let types = self.game.arg_types(formula, expected)?;
        formula
            .args
            .iter()
            .zip(&types)
            .try_for_each(|(arg, ty)| self.expect(arg, ty))
    }
}
