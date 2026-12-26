use super::definition::{Comparison, GameDefinition, Slot};
use super::value::Type;
use anyhow::{Context as _, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::{Display, Formatter};

/// How deep formulas can nest, counting through the named values they read.
const MAX_DEPTH: usize = 30;

/// How many values a formula can read, counting each time it reads one through a named value.
const MAX_READS: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formula {
    pub op: Operation,
    pub args: Vec<Slot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Count,
    Lower,
    Equals,
    Contains,
    Plus,
    Minus,
    Times,
    Divide,
    SecondsSince,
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

impl Display for Operation {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Count => "count of",
            Self::Lower => "trimmed and lowercased",
            Self::Equals => "equals",
            Self::Contains => "contains",
            Self::Plus => "plus",
            Self::Minus => "minus",
            Self::Times => "times",
            Self::Divide => "divided by",
            Self::SecondsSince => "seconds since",
            Self::Item => "item of",
            Self::If => "if",
        })
    }
}

impl GameDefinition {
    pub fn formula_type(&self, formula: &Formula) -> anyhow::Result<Type> {
        let arg = |index: usize| {
            let slot = formula.args.get(index);
            self.slot_type(slot.with_context(|| wrong_arity(formula))?)
        };
        Ok(match formula.op {
            Operation::Count
            | Operation::Plus
            | Operation::Minus
            | Operation::Times
            | Operation::Divide
            | Operation::SecondsSince => Type::Number,
            Operation::Lower => Type::Text,
            Operation::Equals | Operation::Contains => Type::YesNo,
            Operation::Item => arg(1)?.single().clone(),
            Operation::If => arg(1)?,
        })
    }

    /// The type each of the formula's slots must have. The `expected` type is that of the
    /// slot holding the formula, which the branches of an "if" then share.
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
        Ok(match (formula.op, formula.args.as_slice()) {
            (Operation::Count, [list]) => vec![list_type(list)?],
            (Operation::Lower, [_]) => vec![Type::Text],
            (Operation::Equals, [left, _]) => vec![self.slot_type(left)?; 2],
            (Operation::Contains, [left, _]) => {
                let left = self.slot_type(left)?;
                let contains = Comparison::Contains;
                ensure!(contains.fits(&left), "'{contains}' does not fit {left}");
                let right = left.single().clone();
                vec![left, right]
            }
            (Operation::Plus | Operation::Minus | Operation::Times | Operation::Divide, [_, _]) => {
                vec![Type::Number; 2]
            }
            (Operation::SecondsSince, [_]) => vec![Type::Time],
            (Operation::Item, [_, list]) => vec![Type::Number, list_type(list)?],
            (Operation::If, [_, then, _]) => {
                let branch = expected
                    .cloned()
                    .map_or_else(|| self.slot_type(then), anyhow::Ok)?;
                vec![Type::YesNo, branch.clone(), branch]
            }
            _ => bail!(wrong_arity(formula)),
        })
    }

    /// What each named value reads. Fails when one of them reads itself.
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

fn wrong_arity(Formula { op, args }: &Formula) -> String {
    let arity = op.arity();
    format!("'{op}' has {} values, not {arity}", args.len())
}

fn too_deep() -> String {
    format!("formulas are nested more than {MAX_DEPTH} deep, counting named values")
}

/// What working out a slot takes, through its formulas and named values.
#[derive(Debug, Clone, Copy)]
pub struct Reach {
    depth: usize,
    reads: usize,
    pub needs_message: bool,
}

impl Slot {
    fn named_reads(&self) -> Vec<&str> {
        match self {
            Self::Named(name) => vec![name],
            Self::Formula(formula) => formula.args.iter().flat_map(Self::named_reads).collect(),
            _ => Vec::new(),
        }
    }

    /// Fails when the slot takes too much work. `named` holds every named value it reads.
    pub fn reach(&self, named: &HashMap<&str, Reach>) -> anyhow::Result<Reach> {
        let mut reach = Reach {
            depth: 0,
            reads: 1,
            needs_message: matches!(self, Self::Message(_)),
        };
        match self {
            Self::Named(name) => {
                reach = *named
                    .get(name.as_str())
                    .with_context(|| format!("there is no named value '{name}'"))?;
            }
            Self::Formula(formula) => {
                for arg in &formula.args {
                    let arg = arg.reach(named)?;
                    reach.depth = reach.depth.max(arg.depth);
                    reach.reads += arg.reads;
                    reach.needs_message |= arg.needs_message;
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
