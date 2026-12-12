use super::{EncodedMessage, EncodedStep, Encoder, HEX};
use crate::bucket::registry::{RegistryEntry, garde_error};
use rand::seq::IteratorRandom;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
pub struct TtsEncodingDef {
    #[garde(custom(not_reserved))]
    pub name: String,
    #[garde(custom(non_empty_paths))]
    pub character_set: BTreeMap<char, String>,
    #[garde(custom(encodes_with(&self.character_set, self.case_sensitive)))]
    pub encoding: BTreeMap<char, String>,
    #[serde(default)]
    #[garde(skip)]
    pub case_sensitive: bool,
    #[garde(range(min = 0.0, max = f32::MAX))]
    pub encoded_character_pause_seconds: f32,
    #[garde(range(min = 0.0, max = f32::MAX))]
    pub character_pause_seconds: f32,
    #[serde(default)]
    #[garde(inner(range(min = 0.0, max = f32::MAX)))]
    pub word_pause_seconds: Option<f32>,
}

fn not_reserved(name: &String, _: &()) -> garde::Result {
    if name == HEX {
        return Err(garde::Error::new(format!("{HEX:?} is a built-in encoding")));
    }
    Ok(())
}

fn non_empty_paths(character_set: &BTreeMap<char, String>, _: &()) -> garde::Result {
    if let Some((key, _)) = character_set.iter().find(|(_, path)| path.is_empty()) {
        return Err(garde::Error::new(format!("character {key:?} has no file")));
    }
    Ok(())
}

fn encodes_with(
    character_set: &BTreeMap<char, String>,
    case_sensitive: bool,
) -> impl FnOnce(&BTreeMap<char, String>, &()) -> garde::Result + '_ {
    move |encoding, _| {
        let mut folded = HashSet::new();
        for (key, code) in encoding {
            if code.is_empty() {
                return Err(garde::Error::new(format!("character {key:?} has no code")));
            }
            if let Some(symbol) = code.chars().find(|c| !character_set.contains_key(c)) {
                return Err(garde::Error::new(format!(
                    "character {key:?} uses {symbol:?}, which is not in the character set"
                )));
            }
            if !case_sensitive && !folded.insert(key.to_lowercase().collect::<String>()) {
                return Err(garde::Error::new(format!(
                    "character {key:?} appears twice when case is ignored"
                )));
            }
        }
        Ok(())
    }
}

impl RegistryEntry for TtsEncodingDef {
    const KIND: &'static str = "TTS encoding";
    const DEFAULTS: &'static [&'static str] = &[include_str!("default_encodings/morse.json")];

    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> anyhow::Result<()> {
        garde::Validate::validate(self).map_err(garde_error)
    }
}

impl TtsEncodingDef {
    fn code_for(&self, c: char) -> Option<&str> {
        self.encoding
            .get(&c)
            .or_else(|| {
                if self.case_sensitive {
                    return None;
                }
                self.encoding
                    .iter()
                    .find(|(key, _)| key.to_lowercase().eq(c.to_lowercase()))
                    .map(|(_, code)| code)
            })
            .map(String::as_str)
    }

    fn word_pause(&self) -> f32 {
        self.word_pause_seconds
            .unwrap_or(self.character_pause_seconds)
    }
}

impl Encoder for TtsEncodingDef {
    fn required_files(&self, prefix: &str) -> Vec<String> {
        let mut files: Vec<_> = self
            .character_set
            .values()
            .map(|path| format!("{prefix}{path}"))
            .collect();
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
            .filter(|c| c.is_whitespace() || self.code_for(*c).is_some())
            .peekable();
        while let Some(c) = letters.next() {
            let Some(code) = self.code_for(c) else {
                hint.push(c);
                continue;
            };
            hint.extend(self.character_set.keys().choose(&mut rng));
            for symbol in code.chars() {
                steps.push(EncodedStep::Sound(format!(
                    "{prefix}{}",
                    self.character_set[&symbol]
                )));
                steps.push(EncodedStep::Pause(Duration::from_secs_f32(
                    self.encoded_character_pause_seconds,
                )));
            }
            steps.pop();
            let pause = if letters
                .peek()
                .is_some_and(|next| self.code_for(*next).is_some())
            {
                self.character_pause_seconds
            } else {
                self.word_pause()
            };
            steps.push(EncodedStep::Pause(Duration::from_secs_f32(pause)));
        }
        Ok(EncodedMessage { hint, steps })
    }
}
