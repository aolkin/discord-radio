mod definition;
mod hex;
#[cfg(test)]
mod tests;

pub use definition::TtsEncodingDef;

use crate::audio::dj::config::registry::FileReference;
use crate::bucket::FileResolver;
use crate::bucket::registry::{JsonRegistry, RegistryEntry};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

pub const HEX: &str = "hex";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncodedStep {
    Sound(String),
    Pause(Duration),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EncodedMessage {
    pub hint: String,
    pub steps: Vec<EncodedStep>,
    pub repeat_pause: Duration,
}

impl EncodedMessage {
    pub fn sound_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| matches!(step, EncodedStep::Sound(_)))
            .count()
    }
}

trait Encoder: Send + Sync {
    fn required_files(&self, prefix: &str) -> Vec<String>;
    fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage>;
}

pub struct TtsEncodings {
    pub registry: JsonRegistry<TtsEncodingDef>,
    audio_root: String,
}

impl TtsEncodings {
    pub fn new(registry: JsonRegistry<TtsEncodingDef>, audio_root: String) -> Self {
        Self {
            registry,
            audio_root,
        }
    }

    pub fn names(&self) -> Vec<String> {
        let mut names = self.registry.list();
        names.push(HEX.to_string());
        names.sort();
        names
    }

    pub fn encoder(&self, name: &str) -> anyhow::Result<TtsEncoder> {
        if name == HEX {
            return Ok(TtsEncoder(Arc::new(hex::Hex)));
        }
        Ok(TtsEncoder(self.registry.require(name)?))
    }

    pub fn audio_folder(&self, name: &str) -> String {
        format!("{}{name}/", self.audio_root)
    }

    pub fn files_referencing(&self, key: &str) -> Vec<FileReference> {
        let file = format!("s3://{key}");
        self.names()
            .into_iter()
            .filter(|name| {
                self.encoder(name).is_ok_and(|encoder| {
                    encoder
                        .required_files(&self.audio_folder(name))
                        .contains(&file)
                })
            })
            .map(|name| FileReference {
                kind: TtsEncodingDef::KIND,
                name,
            })
            .collect()
    }
}

pub struct TtsEncoder(Arc<dyn Encoder>);

impl TtsEncoder {
    pub fn required_files(&self, prefix: &str) -> Vec<String> {
        self.0.required_files(prefix)
    }

    pub fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage> {
        let mut message = self.0.encode(prefix, text)?;
        if matches!(message.steps.last(), Some(EncodedStep::Pause(_))) {
            message.steps.pop();
        }
        Ok(message)
    }
}

pub async fn list_missing_files(
    file_resolver: &FileResolver,
    encoder: &TtsEncoder,
    folder: &str,
) -> anyhow::Result<Vec<String>> {
    let present = file_resolver
        .list_files(folder)
        .await
        .with_context(|| format!("listing audio folder {folder:?}"))?;
    Ok(encoder
        .required_files("")
        .into_iter()
        .filter(|name| !present.contains(name))
        .collect())
}
