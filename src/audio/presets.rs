use crate::audio::dsp::effects::EffectParams;
use crate::bucket::registry::{JsonRegistry, RegistryEntry, is_valid_name};
use anyhow::anyhow;
use indexmap::IndexMap;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const MAX_EFFECTS: usize = 16;

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct SignalParameters {
    pub name: String,
    #[serde(with = "effect_list")]
    pub effects: IndexMap<String, EffectParams>,
}

#[derive(Deserialize)]
struct NamedEffect {
    name: String,
    #[serde(flatten)]
    params: EffectParams,
}

#[derive(Serialize)]
struct NamedEffectRef<'a> {
    name: &'a str,
    #[serde(flatten)]
    params: &'a EffectParams,
}

mod effect_list {
    use super::*;

    pub fn serialize<S: Serializer>(
        effects: &IndexMap<String, EffectParams>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            effects
                .iter()
                .map(|(name, params)| NamedEffectRef { name, params }),
        )
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<IndexMap<String, EffectParams>, D::Error> {
        let mut effects = IndexMap::new();
        for NamedEffect { name, params } in Vec::<NamedEffect>::deserialize(deserializer)? {
            if effects.contains_key(&name) {
                return Err(D::Error::custom(format!(
                    "effect name `{name}` is used more than once"
                )));
            }
            effects.insert(name, params);
        }
        Ok(effects)
    }
}

impl garde::Validate for SignalParameters {
    type Context = ();

    fn validate_into(
        &self,
        context: &(),
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        let effects = parent().join("effects");
        if self.effects.len() > MAX_EFFECTS {
            report.append(
                effects.clone(),
                garde::Error::new(format!("length is greater than {MAX_EFFECTS}")),
            );
        }
        for (name, params) in &self.effects {
            let effect = effects.join(name);
            if !(1..=32).contains(&name.chars().count()) || !is_valid_name(name) {
                report.append(
                    effect.clone(),
                    garde::Error::new(
                        "name must be 1 to 32 characters of letters, digits, '-' and '_'",
                    ),
                );
            }
            garde::Validate::validate_into(params, context, &mut || effect.clone(), report);
        }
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
        garde::Validate::validate(self)
            .map_err(|report| anyhow!(report.to_string().trim_end().to_owned()))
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
