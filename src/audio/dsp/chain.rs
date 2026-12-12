use crate::audio::dsp::effects::AnyProcessor;
use crate::audio::dsp::effects::EffectEntry;
use crate::audio::dsp::sources::SourceEntry;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::presets::{MAX_EFFECTS, SignalParameters, validate_chain};
use crate::bucket::registry::garde_error;
use anyhow::{Context, anyhow, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct SignalProcessorStage {
    processor: AnyProcessor,
    entry: EffectEntry,
}

impl Configurable for SignalProcessorStage {
    type Params = EffectEntry;

    fn new(entry: &EffectEntry) -> Self {
        Self {
            processor: AnyProcessor::new(&entry.params),
            entry: entry.clone(),
        }
    }

    fn update(&mut self, entry: &EffectEntry) {
        self.processor.update(&entry.params);
        self.entry = entry.clone();
    }
}

impl FrameProcessor for SignalProcessorStage {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let wet = self.processor.process_frame(frame);
        let mix = self.entry.mix;
        if mix == 1.0 {
            return wet;
        }
        frame * (1.0 - mix) + wet * mix
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ChainEdit {
    SetEffect {
        name: String,
        #[serde(flatten)]
        entry: EffectEntry,
    },
    DeleteEffect {
        name: String,
    },
    SetChain {
        chain: Vec<String>,
    },
}

#[derive(Clone)]
pub struct SignalChain {
    stages: BTreeMap<String, SignalProcessorStage>,
    order: Vec<String>,
}

impl SignalChain {
    pub fn edit(&mut self, edits: Vec<ChainEdit>) -> anyhow::Result<()> {
        let mut edited = self.clone();
        for (position, edit) in edits.into_iter().enumerate() {
            edited
                .apply(edit)
                .with_context(|| format!("edit {position}"))?;
        }
        *self = edited;
        Ok(())
    }

    fn apply(&mut self, edit: ChainEdit) -> anyhow::Result<()> {
        match edit {
            ChainEdit::SetEffect { name, entry } => {
                garde::Validate::validate(&entry).map_err(garde_error)?;
                let reused = self.stages.remove(&name).and_then(|mut stage| {
                    stage.processor.update(&entry.params).then(|| {
                        stage.entry = entry.clone();
                        stage
                    })
                });
                let stage = reused.unwrap_or_else(|| SignalProcessorStage::new(&entry));
                self.stages.insert(name, stage);
                if self.stages.len() > MAX_EFFECTS {
                    bail!("a preset holds at most {MAX_EFFECTS} effects");
                }
            }
            ChainEdit::DeleteEffect { name } => {
                self.order.retain(|ordered| ordered != &name);
                self.stages.remove(&name);
            }
            ChainEdit::SetChain { chain } => {
                validate_chain(&chain, |name| self.stages.contains_key(name))
                    .map_err(|e| anyhow!(e.to_string()))?;
                self.order = chain;
            }
        }
        Ok(())
    }
}

impl SignalParameters {
    pub fn from_chain(name: String, chain: &SignalChain, sources: Vec<SourceEntry>) -> Self {
        Self {
            name,
            sources,
            effects: chain
                .stages
                .iter()
                .map(|(name, stage)| (name.clone(), stage.entry.clone()))
                .collect(),
            chain: chain.order.clone(),
        }
    }
}

impl From<&SignalParameters> for SignalChain {
    fn from(value: &SignalParameters) -> Self {
        Self {
            stages: value
                .effects
                .iter()
                .map(|(name, entry)| (name.clone(), SignalProcessorStage::new(entry)))
                .collect(),
            order: value.chain.clone(),
        }
    }
}

impl FrameProcessor for SignalChain {
    fn process_frame(&mut self, frame: Frame) -> Frame {
        let stages = &mut self.stages;
        self.order
            .iter()
            .fold(frame, |frame, name| match stages.get_mut(name) {
                Some(stage) => stage.process_frame(frame),
                None => {
                    tracing::warn!("No stage for chain entry {name:?}");
                    frame
                }
            })
    }
}
