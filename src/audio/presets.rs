use crate::bucket::registry::{JsonRegistry, RegistryEntry};
use anyhow::anyhow;
use serde::{Deserialize, Serialize};

const BANDPASS_HZ: (f32, f32) = (20.0, 20000.0);
const DROPOUT_MS: (f32, f32) = (0.0, 2000.0);

#[derive(Deserialize, Serialize, Clone, Debug, garde::Validate)]
pub struct SignalParameters {
    #[garde(skip)]
    pub name: String,

    #[garde(
        range(min = BANDPASS_HZ.0, max = BANDPASS_HZ.1),
        custom(below("bandpass_high", self.bandpass_high))
    )]
    pub bandpass_low: f32,
    #[garde(range(min = BANDPASS_HZ.0, max = BANDPASS_HZ.1))]
    pub bandpass_high: f32,

    /// Noise levels (0.0-2.0) use perceptual (dB-based) scaling:
    /// - 0.0 = silence
    /// - 0.5 = moderate (-30dB)
    /// - 1.0 = reference level (0dB)
    /// - 2.0 = boosted (+18dB)
    #[garde(range(min = 0.0, max = 2.0))]
    pub white_noise_level: f32,
    #[garde(range(min = 0.0, max = 2.0))]
    pub pink_noise_level: f32,
    #[garde(range(min = 0.0, max = 2.0))]
    pub brown_noise_level: f32,

    #[garde(range(min = 0.0, max = 1.0))]
    pub tremolo_depth: f32,
    #[garde(range(min = 0.0, max = 20.0))]
    pub tremolo_rate: f32,
    #[garde(range(min = 0.0, max = 1.0))]
    pub tremolo_jitter: f32,

    #[garde(range(min = 0.0, max = 100.0))]
    pub clip_pregain: f32,
    #[garde(range(min = 0.0, max = 2.0))]
    pub clip_threshold: f32,
    #[garde(range(min = 1, max = 16))]
    pub bitcrush_bits: Option<u8>,

    #[garde(range(min = 0.0, max = 1.0))]
    pub dropout_probability: f32,
    #[garde(custom(dropout_duration))]
    pub dropout_duration_ms: (f32, f32),
}

fn below(field: &'static str, limit: f32) -> impl FnOnce(&f32, &()) -> garde::Result {
    move |value, _| {
        if *value >= limit {
            return Err(garde::Error::new(format!("not below {field} ({limit})")));
        }
        Ok(())
    }
}

fn dropout_duration((shortest, longest): &(f32, f32), _: &()) -> garde::Result {
    let (min, max) = DROPOUT_MS;
    if !(min..=max).contains(shortest) || !(min..=max).contains(longest) {
        return Err(garde::Error::new(format!(
            "lower than {min} or greater than {max}"
        )));
    }
    if shortest > longest {
        return Err(garde::Error::new("min greater than max"));
    }
    Ok(())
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
mod tests {
    use super::*;

    fn clear() -> SignalParameters {
        serde_json::from_str(include_str!("default_presets/clear_signal.json")).unwrap()
    }

    #[test]
    fn validate_rejects_values_that_break_the_dsp() {
        assert!(clear().validate().is_ok());
        let cases: [fn(&mut SignalParameters); 5] = [
            |p| p.bandpass_high = 24000.0,
            |p| p.bandpass_low = 20000.0,
            |p| p.bandpass_low = 0.0,
            |p| p.dropout_duration_ms = (100.0, 50.0),
            |p| p.bitcrush_bits = Some(255),
        ];
        for mutate in cases {
            let mut preset = clear();
            mutate(&mut preset);
            assert!(preset.validate().is_err());
        }
    }
}
