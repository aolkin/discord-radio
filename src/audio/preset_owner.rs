use crate::audio::presets::{EffectEdit, PresetChange, SignalParameters};
use crate::audio::processor::ProcessorRef;
use std::time::Duration;
use tokio::sync::Mutex;

const LIVE_EDIT_FADE_MS: f32 = 50.0;

#[derive(Clone)]
pub struct CurrentPreset {
    pub parameters: SignalParameters,
    pub edited: bool,
}

pub struct PresetOwner {
    current: Mutex<CurrentPreset>,
    processor: ProcessorRef,
}

impl PresetOwner {
    pub fn new(parameters: SignalParameters, processor: ProcessorRef) -> Self {
        Self {
            current: Mutex::new(CurrentPreset {
                parameters,
                edited: false,
            }),
            processor,
        }
    }

    pub async fn current(&self) -> CurrentPreset {
        self.current.lock().await.clone()
    }

    pub async fn transition(&self, to: &SignalParameters, fade: Duration) -> bool {
        let mut current = self.current.lock().await;
        if current.parameters == *to {
            return false;
        }
        self.processor
            .write()
            .await
            .start_transition(to, fade.as_secs_f32() * 1000.0);
        *current = CurrentPreset {
            parameters: to.clone(),
            edited: false,
        };
        true
    }

    pub async fn apply_edits(&self, edits: Vec<EffectEdit>) -> anyhow::Result<SignalParameters> {
        let mut current = self.current.lock().await;
        if edits.is_empty() {
            return Ok(current.parameters.clone());
        }
        let (parameters, change) = current.parameters.updated(edits)?;
        {
            let mut processor = self.processor.write().await;
            match change {
                PresetChange::Structure => {
                    processor.start_transition(&parameters, LIVE_EDIT_FADE_MS)
                }
                PresetChange::Params(updates) => processor.update_stages(updates),
            }
        }
        *current = CurrentPreset {
            parameters,
            edited: true,
        };
        Ok(current.parameters.clone())
    }
}
