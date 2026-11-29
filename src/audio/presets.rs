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

impl SignalParameters {
    pub fn interpolate(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv_t = 1.0 - t;

        Self {
            name: format!("{}→{}", self.name, other.name),
            bandpass_low: self.bandpass_low * inv_t + other.bandpass_low * t,
            bandpass_high: self.bandpass_high * inv_t + other.bandpass_high * t,
            // Interpolate noise levels linearly in perceptual space.
            // The perceptual scale (0.0-2.0) already maps linearly to dB,
            // so linear interpolation here gives smooth perceptual transitions.
            white_noise_level: self.white_noise_level * inv_t + other.white_noise_level * t,
            pink_noise_level: self.pink_noise_level * inv_t + other.pink_noise_level * t,
            brown_noise_level: self.brown_noise_level * inv_t + other.brown_noise_level * t,
            tremolo_depth: self.tremolo_depth * inv_t + other.tremolo_depth * t,
            tremolo_rate: self.tremolo_rate * inv_t + other.tremolo_rate * t,
            tremolo_jitter: self.tremolo_jitter * inv_t + other.tremolo_jitter * t,
            clip_pregain: self.clip_pregain * inv_t + other.clip_pregain * t,
            clip_threshold: self.clip_threshold * inv_t + other.clip_threshold * t,
            bitcrush_bits: if t < 0.5 {
                self.bitcrush_bits
            } else {
                other.bitcrush_bits
            },
            dropout_probability: self.dropout_probability * inv_t + other.dropout_probability * t,
            dropout_duration_ms: (
                self.dropout_duration_ms.0 * inv_t + other.dropout_duration_ms.0 * t,
                self.dropout_duration_ms.1 * inv_t + other.dropout_duration_ms.1 * t,
            ),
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
