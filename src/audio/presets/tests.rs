use super::*;
use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
use crate::audio::dsp::effects::noise::NoiseParams;

fn entry(params: EffectParams) -> EffectEntry {
    EffectEntry { params }
}

fn preset(effects: Vec<EffectEntry>) -> SignalParameters {
    SignalParameters {
        name: "test".to_owned(),
        effects,
    }
}

fn noise(level: f32) -> EffectParams {
    EffectParams::PinkNoise(NoiseParams { level })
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
    let pink = || noise(0.5);
    let cases = [
        vec![entry(lowpass(24000.0))],
        vec![entry(highpass(0.0))],
        vec![entry(EffectParams::Dropout(DropoutParams {
            probability: 0.5,
            min_ms: 100.0,
            max_ms: 50.0,
        }))],
        vec![entry(EffectParams::Bitcrush(BitcrushParams { bits: 0 }))],
        vec![entry(noise(2.5))],
        (0..17).map(|_| entry(pink())).collect(),
    ];
    for effects in cases {
        assert!(preset(effects).validate().is_err());
    }
}

#[test]
fn live_edits_target_effects_by_position() {
    let base = preset(vec![entry(noise(1.0)), entry(lowpass(4000.0))]);
    let edit = |json: serde_json::Value| -> EffectEdit { serde_json::from_value(json).unwrap() };
    let mut edited = base.clone();
    for json in [
        serde_json::json!({ "op": "add", "index": 1, "kind": "highpass", "params": { "frequency": 200.0 } }),
        serde_json::json!({ "op": "set_params", "index": 0, "kind": "pink_noise", "params": { "level": 0.5 } }),
        serde_json::json!({ "op": "move", "from": 0, "to": 2 }),
        serde_json::json!({ "op": "remove", "index": 1 }),
    ] {
        edited.apply(edit(json)).unwrap();
    }
    assert_eq!(
        edited.effects,
        vec![entry(highpass(200.0)), entry(noise(0.5))]
    );
    let mut rejected = base.clone();
    let too_loud = rejected
        .apply(edit(
            serde_json::json!({ "op": "set_params", "index": 0, "kind": "pink_noise", "params": { "level": 2.5 } }),
        ))
        .unwrap_err();
    assert!(format!("{too_loud:#}").contains("effects[0].params.level"));
    for json in [
        serde_json::json!({ "op": "add", "index": 3, "kind": "highpass", "params": { "frequency": 200.0 } }),
        serde_json::json!({ "op": "set_params", "index": 0, "kind": "pink_noise", "params": {} }),
        serde_json::json!({ "op": "set_params", "index": 0, "kind": "white_noise", "params": { "level": 0.5 } }),
        serde_json::json!({ "op": "set_params", "index": 2, "kind": "lowpass", "params": { "frequency": 2000.0 } }),
        serde_json::json!({ "op": "move", "from": 0, "to": 2 }),
        serde_json::json!({ "op": "remove", "index": 2 }),
    ] {
        let result = serde_json::from_value::<EffectEdit>(json)
            .map_err(anyhow::Error::from)
            .and_then(|edit| rejected.apply(edit));
        assert!(result.is_err());
    }
    assert_eq!(rejected.effects, base.effects);
}
