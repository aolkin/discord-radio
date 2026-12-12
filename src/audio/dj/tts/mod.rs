mod definition;
mod hex;
#[cfg(test)]
mod tests;

pub use definition::TtsEncodingDef;

use crate::bucket::FileResolver;
use crate::bucket::registry::RegistryEntry;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::time::Duration;

pub const HEX: &str = "hex";

static MORSE: LazyLock<TtsEncodingDef> = LazyLock::new(|| {
    let morse: TtsEncodingDef =
        serde_json::from_str(TtsEncodingDef::DEFAULTS[0]).expect("the morse encoding parses");
    morse.validate().expect("the morse encoding is valid");
    morse
});

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    strum::Display,
    poise::ChoiceParameter,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum TtsEncoding {
    #[default]
    #[name = "hex"]
    Hex,
    #[name = "morse"]
    Morse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncodedStep {
    Sound(String),
    Pause(Duration),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EncodedMessage {
    pub hint: String,
    pub steps: Vec<EncodedStep>,
}

impl EncodedMessage {
    pub fn sound_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| matches!(step, EncodedStep::Sound(_)))
            .count()
    }
}

trait Encoder {
    fn required_files(&self, prefix: &str) -> Vec<String>;
    fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage>;
    fn end_pause(&self) -> Duration;
}

impl TtsEncoding {
    fn encoder(self) -> &'static dyn Encoder {
        match self {
            Self::Hex => &hex::Hex,
            Self::Morse => &*MORSE,
        }
    }

    pub fn required_files(self, prefix: &str) -> Vec<String> {
        self.encoder().required_files(prefix)
    }

    pub fn encode(self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage> {
        let mut message = self.encoder().encode(prefix, text)?;
        if !message.steps.is_empty() {
            if matches!(message.steps.last(), Some(EncodedStep::Pause(_))) {
                message.steps.pop();
            }
            message
                .steps
                .push(EncodedStep::Pause(self.encoder().end_pause()));
        }
        Ok(message)
    }
}

pub async fn list_missing_files(
    file_resolver: &FileResolver,
    encoding: TtsEncoding,
    folder: &str,
) -> anyhow::Result<Vec<String>> {
    let present = file_resolver
        .list_files(folder)
        .await
        .with_context(|| format!("listing audio folder {folder:?}"))?;
    Ok(encoding
        .required_files("")
        .into_iter()
        .filter(|name| !present.contains(name))
        .collect())
}
