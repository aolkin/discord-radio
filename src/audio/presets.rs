use crate::audio::dsp::Configurable;
use crate::audio::dsp::chain::SignalProcessorStage;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::audio::frame_counter::FrameCounter;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, garde_error};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::mem::discriminant;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(dive)]
    pub sources: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(length(max = 16), dive)]
    pub effects: Vec<EffectEntry>,
}

pub trait ListEntry: Clone {
    fn same_kind(&self, other: &Self) -> bool;
}

impl ListEntry for EffectEntry {
    fn same_kind(&self, other: &Self) -> bool {
        discriminant(&self.params) == discriminant(&other.params)
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", content = "entry", rename_all = "snake_case")]
pub enum EditOp<T> {
    Add(T),
    Set(T),
    Replace(T),
    Remove,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "S::Params: Deserialize<'de>"))]
pub struct ListEdit<S: Configurable> {
    index: usize,
    #[serde(flatten)]
    op: EditOp<S::Params>,
    #[serde(skip)]
    stage: Option<S>,
}

impl<S: Configurable<Params: ListEntry>> ListEdit<S> {
    fn apply(&self, entries: &mut Vec<S::Params>) -> anyhow::Result<()> {
        let index = self.index;
        match &self.op {
            EditOp::Add(entry) => {
                if index > entries.len() {
                    bail!("index {index} is past the end of the list");
                }
                entries.insert(index, entry.clone());
            }
            EditOp::Set(entry) | EditOp::Replace(entry) => {
                let Some(current) = entries.get_mut(index) else {
                    bail!("no entry at index {index}");
                };
                if matches!(self.op, EditOp::Set(_)) && !current.same_kind(entry) {
                    bail!("entry {index} is a different kind");
                }
                *current = entry.clone();
            }
            EditOp::Remove => {
                if index >= entries.len() {
                    bail!("no entry at index {index}");
                }
                entries.remove(index);
            }
        }
        Ok(())
    }

    fn prepare(&mut self, clock: &FrameCounter) {
        if let EditOp::Add(entry) | EditOp::Replace(entry) = &self.op {
            self.stage = Some(S::new(entry, clock));
        }
    }

    pub fn changes_structure(&self) -> bool {
        !matches!(self.op, EditOp::Set(_))
    }

    pub fn apply_to(self, stages: &mut Vec<S>) {
        let index = self.index;
        match (self.op, self.stage) {
            (EditOp::Set(entry), _) => stages[index].update(&entry),
            (EditOp::Remove, _) => drop(stages.remove(index)),
            (EditOp::Add(_), Some(stage)) => stages.insert(index, stage),
            (EditOp::Replace(_), Some(stage)) => stages[index] = stage,
            (EditOp::Add(_) | EditOp::Replace(_), None) => {
                unreachable!("prepare builds a stage for every add and replace")
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum SignalEdit {
    Effects(ListEdit<SignalProcessorStage>),
}

impl SignalEdit {
    fn apply(&self, preset: &mut SignalParameters) -> anyhow::Result<()> {
        match self {
            Self::Effects(edit) => edit.apply(&mut preset.effects).context("effects"),
        }
    }

    pub fn prepare(&mut self, clock: &FrameCounter) {
        match self {
            Self::Effects(edit) => edit.prepare(clock),
        }
    }
}

impl SignalParameters {
    pub fn updated(&self, edits: &[SignalEdit]) -> anyhow::Result<Self> {
        let mut edited = self.clone();
        for (position, edit) in edits.iter().enumerate() {
            edit.apply(&mut edited)
                .with_context(|| format!("edit {position}"))?;
        }
        edited.validate()?;
        Ok(edited)
    }
}

impl RegistryEntry for SignalParameters {
    const KIND: &'static str = "signal preset";
    const DEFAULTS: &'static [&'static str] = &[
        include_str!("default_presets/clear_signal.json"),
        include_str!("default_presets/strong_signal.json"),
        include_str!("default_presets/fading_signal.json"),
        include_str!("default_presets/weak_signal.json"),
        include_str!("default_presets/noise_pink.json"),
        include_str!("default_presets/noise_brown.json"),
        include_str!("default_presets/noise_white.json"),
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

impl JsonRegistry<SignalParameters> {
    pub fn default_preset(&self) -> SignalParameters {
        (*self
            .get("clear_signal")
            .expect("clear_signal is a default preset"))
        .clone()
    }
}

#[cfg(test)]
mod tests;
