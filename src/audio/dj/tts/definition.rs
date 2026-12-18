use super::{EncodedMessage, EncodedStep, Encoder, HEX};
use crate::audio::dj::serde::{millis, millis_opt};
use crate::bucket::registry::{RegistryEntry, garde_error};
use anyhow::Context;
use rand::seq::IteratorRandom;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
#[garde(allow_unvalidated)]
pub struct TtsEncodingDef {
    pub name: String,
    pub character_set: BTreeMap<char, String>,
    #[garde(custom(uses_only(&self.character_set)))]
    pub encoding: BTreeMap<char, String>,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub hint_symbols: Vec<String>,
    pub pause_ms: Pauses,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_terminator: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Pauses {
    #[serde(with = "millis")]
    pub encoded_character: Duration,
    #[serde(with = "millis")]
    pub character: Duration,
    #[serde(default, with = "millis")]
    pub word: Duration,
    #[serde(default, with = "millis")]
    pub repeat: Duration,
    #[serde(default, with = "millis_opt")]
    pub before_terminator: Option<Duration>,
}

fn uses_only(
    character_set: &BTreeMap<char, String>,
) -> impl FnOnce(&BTreeMap<char, String>, &()) -> garde::Result + '_ {
    move |encoding, _| {
        for (key, code) in encoding {
            if code.is_empty() {
                return Err(garde::Error::new(format!("character {key:?} has no code")));
            }
            if let Some(symbol) = code.chars().find(|c| !character_set.contains_key(c)) {
                return Err(garde::Error::new(format!(
                    "character {key:?} uses {symbol:?}, which is not in the character set"
                )));
            }
        }
        Ok(())
    }
}

impl RegistryEntry for TtsEncodingDef {
    const KIND: &'static str = "TTS encoding";
    const DEFAULTS: &'static [&'static str] = &[include_str!("default_encodings/morse.json")];
    const RESERVED: &'static [&'static str] = &[HEX];

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

impl TtsEncodingDef {
    fn terminator(&self) -> Option<&str> {
        self.character_terminator
            .as_deref()
            .filter(|path| !path.trim().is_empty())
    }

    fn code_for(&self, c: char) -> Option<&str> {
        self.encoding
            .get(&c)
            .or_else(|| {
                if self.case_sensitive {
                    return None;
                }
                let inverted = if c.is_ascii_uppercase() {
                    c.to_ascii_lowercase()
                } else {
                    c.to_ascii_uppercase()
                };
                self.encoding.get(&inverted)
            })
            .map(String::as_str)
    }
}

impl Encoder for TtsEncodingDef {
    fn required_files(&self, prefix: &str) -> Vec<String> {
        let mut files: Vec<_> = self
            .character_set
            .values()
            .map(|path| format!("{prefix}{path}"))
            .collect();
        files.extend(self.terminator().map(|path| format!("{prefix}{path}")));
        files.sort();
        files.dedup();
        files
    }

    fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage> {
        let mut rng = rand::rng();
        let mut hint = String::new();
        let mut steps = Vec::new();
        let mut letters = text
            .chars()
            .map(|c| (c, self.code_for(c)))
            .filter(|(c, code)| code.is_some() || c.is_whitespace())
            .peekable();
        while let Some((c, code)) = letters.next() {
            let Some(code) = code else {
                hint.push(c);
                continue;
            };
            if self.hint_symbols.is_empty() {
                hint.extend(self.character_set.keys().choose(&mut rng));
            } else {
                hint.extend(
                    self.hint_symbols
                        .iter()
                        .choose(&mut rng)
                        .map(String::as_str),
                );
            }
            for (index, symbol) in code.chars().enumerate() {
                if index > 0 {
                    steps.push(EncodedStep::Pause(self.pause_ms.encoded_character));
                }
                let path = self
                    .character_set
                    .get(&symbol)
                    .with_context(|| format!("{symbol:?} is not in the character set"))?;
                steps.push(EncodedStep::Sound(format!("{prefix}{path}")));
            }
            if let Some(path) = self.terminator() {
                steps.push(EncodedStep::Pause(
                    self.pause_ms
                        .before_terminator
                        .unwrap_or(self.pause_ms.encoded_character),
                ));
                steps.push(EncodedStep::Sound(format!("{prefix}{path}")));
            }
            let pause = if matches!(letters.peek(), Some((_, Some(_)))) {
                self.pause_ms.character
            } else {
                self.pause_ms.word.max(self.pause_ms.character)
            };
            steps.push(EncodedStep::Pause(pause));
        }
        Ok(EncodedMessage {
            hint,
            steps,
            repeat_pause: self.pause_ms.repeat,
        })
    }
}
