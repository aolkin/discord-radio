mod definition;
mod hex;
#[cfg(test)]
mod tests;

pub use definition::TtsEncodingDef;

use crate::audio::dj::config::registry::FileReference;
use crate::bucket::registry::{JsonRegistry, RegistryEntry};
use crate::bucket::{FileResolver, is_plain_path, with_trailing_slash};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

pub const HEX: &str = "hex";
pub const TTS_ROOT: &str = "tts/";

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

pub trait Encoder: Send + Sync {
    fn required_files(&self, prefix: &str) -> Vec<String>;
    fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage>;

    fn encode_message(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage> {
        let mut message = self.encode(prefix, text)?;
        if matches!(message.steps.last(), Some(EncodedStep::Pause(_))) {
            message.steps.pop();
        }
        Ok(message)
    }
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

    pub fn encoder(&self, name: &str) -> anyhow::Result<Arc<dyn Encoder>> {
        if name == HEX {
            return Ok(Arc::new(hex::Hex));
        }
        Ok(self.registry.require(name)?)
    }

    pub fn audio_folder(&self, name: &str) -> String {
        match self.registry.get(name) {
            Some(def) => self.definition_folder(&def),
            None => format!("{}{name}/", self.audio_root),
        }
    }

    pub fn definition_folder(&self, def: &TtsEncodingDef) -> String {
        match &def.folder {
            Some(folder) => with_trailing_slash(folder),
            None => format!("{}{}/", self.audio_root, def.name),
        }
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

pub async fn list_missing_files(
    file_resolver: &FileResolver,
    encoder: &dyn Encoder,
    folder: &str,
) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let present = file_resolver
        .list_files(folder)
        .await
        .with_context(|| format!("listing audio folder {folder:?}"))?;
    let (valid, invalid): (Vec<_>, Vec<_>) = encoder
        .required_files("")
        .into_iter()
        .partition(|name| is_plain_path(name));
    let missing = valid
        .into_iter()
        .filter(|name| !present.contains(name))
        .collect();
    Ok((missing, invalid))
}
