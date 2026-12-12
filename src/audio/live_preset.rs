use crate::audio::presets::{ChainEdit, SignalParameters};
use crate::audio::processor::ProcessorRef;
use std::time::Duration;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct CurrentPreset {
    pub parameters: SignalParameters,
    pub edited: bool,
}

pub struct LivePreset {
    current: Mutex<CurrentPreset>,
    processor: ProcessorRef,
}

impl LivePreset {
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

    pub async fn apply_edits(&self, edits: Vec<ChainEdit>) -> anyhow::Result<SignalParameters> {
        let mut current = self.current.lock().await;
        if edits.is_empty() {
            return Ok(current.parameters.clone());
        }
        let parameters = current.parameters.updated(edits)?;
        self.processor
            .write()
            .await
            .edit_chain(&parameters);
        *current = CurrentPreset {
            parameters,
            edited: true,
        };
        Ok(current.parameters.clone())
    }
}
