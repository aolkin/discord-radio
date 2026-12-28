use super::declarations::Declarations;
use super::definition::{Comparison, MessageDetail, Slot};
use super::value::Type;
use anyhow::{Context as _, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_DEPTH: usize = 30;

const MAX_READS: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formula {
    pub op: Operation,
    pub args: Vec<Slot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Operation {
    #[strum(to_string = "count of")]
    Count,
    #[strum(to_string = "trimmed and lowercased")]
    Lower,
    Equals,
    Contains,
    Plus,
    Minus,
    Times,
    #[strum(to_string = "divided by")]
    Divide,
    #[strum(to_string = "seconds since")]
    SecondsSince,
    #[strum(to_string = "item of")]
    Item,
    If,
}

impl Operation {
    fn arity(self) -> usize {
        match self {
            Self::Count | Self::Lower | Self::SecondsSince => 1,
            Self::Equals
            | Self::Contains
            | Self::Plus
            | Self::Minus
            | Self::Times
            | Self::Divide
            | Self::Item => 2,
            Self::If => 3,
        }
    }
}

impl Declarations {
    pub fn formula_type(&self, formula: &Formula) -> anyhow::Result<Type> {
        Ok(match formula.op {
            Operation::Count
            | Operation::Plus
            | Operation::Minus
            | Operation::Times
            | Operation::Divide
            | Operation::SecondsSince => Type::Number,
            Operation::Lower => Type::Text,
            Operation::Equals | Operation::Contains => Type::YesNo,
            Operation::Item => self.slot_type(&formula.args[1])?.single().clone(),
            Operation::If => self.slot_type(&formula.args[1])?,
        })
    }

    pub fn arg_types(
        &self,
        formula: &Formula,
        expected: Option<&Type>,
    ) -> anyhow::Result<Vec<Type>> {
        let list_type = |slot: &Slot| {
            let ty = self.slot_type(slot)?;
            ensure!(matches!(ty, Type::List(_)), "{slot} is {ty}, not a list");
            Ok(ty)
        };
        let args = &formula.args;
        Ok(match formula.op {
            Operation::Count => vec![list_type(&args[0])?],
            Operation::Lower => vec![Type::Text],
            Operation::Equals => vec![self.slot_type(&args[0])?; 2],
            Operation::Contains => {
                let left = self.slot_type(&args[0])?;
                let contains = Comparison::Contains;
                ensure!(contains.fits(&left), "'{contains}' does not fit {left}");
                let right = left.single().clone();
                vec![left, right]
            }
            Operation::Plus | Operation::Minus | Operation::Times | Operation::Divide => {
                vec![Type::Number; 2]
            }
            Operation::SecondsSince => vec![Type::Time],
            Operation::Item => vec![Type::Number, list_type(&args[1])?],
            Operation::If => {
                let branch = expected
                    .cloned()
                    .map_or_else(|| self.slot_type(&args[1]), anyhow::Ok)?;
                vec![Type::YesNo, branch.clone(), branch]
            }
        })
    }

    pub fn named_reaches(&self) -> anyhow::Result<HashMap<&str, Reach>> {
        let mut known = HashMap::new();
        for named in &self.named {
            self.reach_named(&named.name, &mut Vec::new(), &mut known)
                .with_context(|| format!("named value '{}'", named.name))?;
        }
        Ok(known)
    }

    fn reach_named<'a>(
        &'a self,
        name: &'a str,
        path: &mut Vec<&'a str>,
        known: &mut HashMap<&'a str, Reach>,
    ) -> anyhow::Result<()> {
        if known.contains_key(name) {
            return Ok(());
        }
        ensure!(!path.contains(&name), "'{name}' reads itself");
        ensure!(path.len() < MAX_DEPTH, too_deep());
        path.push(name);
        let formula = &self.named_value(name)?.formula;
        for read in formula.named_reads() {
            self.reach_named(read, path, known)?;
        }
        path.pop();
        known.insert(name, formula.reach(known)?);
        Ok(())
    }
}

fn too_deep() -> String {
    format!("formulas are nested more than {MAX_DEPTH} deep, counting named values")
}

#[derive(Debug, Clone, Copy)]
pub struct Reach {
    depth: usize,
    reads: usize,
    pub needs_message: bool,
    pub needs_chat_message: bool,
    pub needs_settings_change: bool,
}

impl Slot {
    fn named_reads(&self) -> Vec<&str> {
        match self {
            Self::Named(name) => vec![name],
            Self::Formula(formula) => formula.args.iter().flat_map(Self::named_reads).collect(),
            _ => Vec::new(),
        }
    }

    pub fn reach(&self, named: &HashMap<&str, Reach>) -> anyhow::Result<Reach> {
        let needs_settings_change = matches!(self, Self::Message(MessageDetail::ChangedSetting));
        let mut reach = Reach {
            depth: 0,
            reads: 1,
            needs_message: matches!(self, Self::Message(_)) && !needs_settings_change,
            needs_chat_message: matches!(
                self,
                Self::Message(MessageDetail::Mentions | MessageDetail::RepliesToBot)
            ),
            needs_settings_change,
        };
        match self {
            Self::Named(name) => {
                reach = *named
                    .get(name.as_str())
                    .with_context(|| format!("there is no named value '{name}'"))?;
            }
            Self::Formula(Formula { op, args }) => {
                ensure!(
                    args.len() == op.arity(),
                    "'{op}' has {} values, not {}",
                    args.len(),
                    op.arity()
                );
                for arg in args {
                    let arg = arg.reach(named)?;
                    reach.depth = reach.depth.max(arg.depth);
                    reach.reads += arg.reads;
                    reach.needs_message |= arg.needs_message;
                    reach.needs_chat_message |= arg.needs_chat_message;
                    reach.needs_settings_change |= arg.needs_settings_change;
                }
                reach.depth += 1;
                ensure!(reach.depth <= MAX_DEPTH, too_deep());
                ensure!(
                    reach.reads <= MAX_READS,
                    "the formula reads more than {MAX_READS} values, counting named values"
                );
            }
            _ => {}
        }
        Ok(reach)
    }
}
