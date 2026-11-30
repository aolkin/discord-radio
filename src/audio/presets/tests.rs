use super::*;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
use crate::audio::dsp::effects::noise::{NoiseColor, NoiseParams};

fn entry(name: &str, params: EffectParams) -> EffectEntry {
    EffectEntry {
        name: name.to_owned(),
        params,
    }
}

fn preset(effects: Vec<EffectEntry>) -> SignalParameters {
    SignalParameters {
        name: "test".to_owned(),
        effects,
    }
}

fn noise(color: NoiseColor, level: f32) -> EffectParams {
    EffectParams::Noise(NoiseParams { color, level })
}

fn highpass(frequency: f32) -> EffectParams {
    EffectParams::Highpass(HighpassParams { frequency })
}

fn lowpass(frequency: f32) -> EffectParams {
    EffectParams::Lowpass(LowpassParams { frequency })
}

#[test]
fn validate_accepts_shipped_presets_and_rejects_values_that_break_the_dsp() {
    let examples = std::fs::read_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/signal_presets"
    ))
    .unwrap()
    .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap());
    for json in SignalParameters::DEFAULTS
        .iter()
        .map(|json| json.to_string())
        .chain(examples)
    {
        let preset: SignalParameters = serde_json::from_str(&json).unwrap();
        preset.validate().unwrap();
    }
    let pink = || noise(NoiseColor::Pink, 0.5);
    let cases = [
        vec![entry("lowpass", lowpass(24000.0))],
        vec![entry("highpass", highpass(0.0))],
        vec![
            entry("highpass", highpass(5000.0)),
            entry("lowpass", lowpass(500.0)),
        ],
        vec![
            entry("highpass", highpass(100.0)),
            entry("lowpass", lowpass(4000.0)),
            entry("highpass_2", highpass(5000.0)),
        ],
        vec![entry(
            "dropout",
            EffectParams::Dropout(DropoutParams {
                probability: 0.5,
                min_ms: 100.0,
                max_ms: 50.0,
            }),
        )],
        vec![entry(
            "bitcrush",
            EffectParams::Bitcrush(BitcrushParams { bits: 0 }),
        )],
        vec![entry("noise", noise(NoiseColor::Pink, 2.5))],
        vec![entry("noise", pink()), entry("noise", pink())],
        vec![entry("bad name", pink())],
        vec![entry("", pink())],
        (0..17)
            .map(|index| entry(&format!("noise{index}"), pink()))
            .collect(),
    ];
    for effects in cases {
        assert!(preset(effects).validate().is_err());
    }
}
