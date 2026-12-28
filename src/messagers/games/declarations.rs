use super::definition::{Declared as _, MessageDetail, NamedValue, Setting, Slot, Var, find};
use super::value::{StoredValues, Type};
use anyhow::{Context as _, bail, ensure};
use serde::{Deserialize, Serialize};
use serenity::model::guild::Guild;
use strum::IntoEnumIterator as _;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Declarations {
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub vars: Vec<Var>,
    #[serde(default)]
    pub named: Vec<NamedValue>,
}

impl Declarations {
    pub fn setting(&self, name: &str) -> Option<&Setting> {
        find(&self.settings, name)
    }

    pub fn var(&self, name: &str) -> Option<&Var> {
        find(&self.vars, name)
    }

    pub fn named_value(&self, name: &str) -> anyhow::Result<&NamedValue> {
        self.named
            .iter()
            .find(|named| named.name == name)
            .with_context(|| format!("there is no named value '{name}'"))
    }

    pub fn slot_type(&self, slot: &Slot) -> anyhow::Result<Type> {
        match slot {
            Slot::Value(json) => Type::of_typed(json),
            Slot::Setting(name) => self
                .setting(name)
                .map(|setting| setting.ty.clone())
                .with_context(|| format!("there is no setting '{name}'")),
            Slot::Var(name) => self.var_type(name).cloned(),
            Slot::Named(name) => self
                .slot_type(&self.named_value(name)?.formula)
                .with_context(|| format!("named value '{name}'")),
            Slot::Formula(formula) => self.formula_type(formula),
            Slot::Message(detail) => Ok(self.detail_type(*detail)),
            Slot::Now => Ok(Type::Time),
            Slot::Script(script) => Ok(script.returns.clone()),
        }
    }

    fn detail_type(&self, detail: MessageDetail) -> Type {
        match detail {
            MessageDetail::Text => Type::Text,
            MessageDetail::Author => Type::User,
            MessageDetail::Mentions => Type::List(Box::new(Type::User)),
            MessageDetail::RepliesToBot => Type::YesNo,
            MessageDetail::ChangedSetting => Type::Choice(
                self.settings
                    .iter()
                    .map(|setting| setting.name.clone())
                    .collect(),
            ),
        }
    }

    pub fn var_type(&self, name: &str) -> anyhow::Result<&Type> {
        self.var(name)
            .map(|var| &var.ty)
            .with_context(|| format!("there is no var '{name}'"))
    }

    pub fn item_type(&self, var: &str) -> anyhow::Result<&Type> {
        match self.var_type(var)? {
            Type::List(item) => Ok(item),
            ty => bail!("'{var}' is {ty}, not a list"),
        }
    }

    pub fn slot_named(&self, name: &str) -> Option<Slot> {
        if self.setting(name).is_some() {
            Some(Slot::Setting(name.to_string()))
        } else if self.var(name).is_some() {
            Some(Slot::Var(name.to_string()))
        } else if self.named_value(name).is_ok() {
            Some(Slot::Named(name.to_string()))
        } else {
            MessageDetail::iter()
                .find(|detail| detail.to_string() == name)
                .map(Slot::Message)
        }
    }

    pub fn initial_vars(&self) -> anyhow::Result<StoredValues> {
        self.vars
            .iter()
            .map(|var| Ok((var.name.clone(), var.ty.to_json(&var.start()?)?)))
            .collect()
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
