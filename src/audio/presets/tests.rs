use super::*;
use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
use crate::audio::dsp::effects::noise::NoiseParams;

fn entry(params: EffectParams) -> EffectEntry {
    EffectEntry { mix: 1.0, params }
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
        vec![EffectEntry {
            mix: 1.5,
            ..entry(noise(0.5))
        }],
        (0..17).map(|_| entry(pink())).collect(),
    ];
    for effects in cases {
        assert!(preset(effects).validate().is_err());
    }
}

#[test]
fn live_edits_apply_as_one_transaction() {
    let base = preset(vec![entry(noise(1.0)), entry(lowpass(4000.0))]);
    let edits = |json: serde_json::Value| -> anyhow::Result<Vec<EffectEdit>> {
        Ok(serde_json::from_value(json)?)
    };
    let (edited, change) = base
        .updated(
            edits(serde_json::json!([
                { "op": "add", "index": 1, "kind": "highpass", "params": { "frequency": 200.0 } },
                { "op": "set_params", "index": 0, "kind": "pink_noise", "params": { "level": 0.5 } },
                { "op": "remove", "index": 0 },
                { "op": "add", "index": 2, "kind": "pink_noise", "params": { "level": 0.5 } },
                { "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(change, PresetChange::Structure);
    assert_eq!(
        edited.effects,
        vec![entry(highpass(200.0)), entry(noise(0.5))]
    );
    let (_, change) = edited
        .updated(
            edits(serde_json::json!([
                { "op": "set_params", "index": 1, "mix": 0.5, "kind": "pink_noise", "params": { "level": 0.25 } },
            ]))
            .unwrap(),
        )
        .unwrap();
    let mixed = EffectEntry {
        mix: 0.5,
        ..entry(noise(0.25))
    };
    assert_eq!(change, PresetChange::Params(vec![(1, mixed)]));
    let too_loud = base
        .updated(
            edits(serde_json::json!([
                { "op": "set_params", "index": 0, "kind": "pink_noise", "params": { "level": 2.5 } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{too_loud:#}").contains("effects[0].params.level"));
    let (loaded, change) = base
        .updated(
            edits(serde_json::json!([
                { "op": "replace", "index": 0, "kind": "highpass", "params": { "frequency": 200.0 } },
                { "op": "remove", "index": 1 },
                { "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(change, PresetChange::Structure);
    assert_eq!(loaded.effects, vec![entry(highpass(200.0))]);
    let second_fails = base
        .updated(
            edits(serde_json::json!([
                { "op": "remove", "index": 0 },
                { "op": "replace", "index": 2, "kind": "highpass", "params": { "frequency": 200.0 } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{second_fails:#}").contains("edit 1"));
    for json in [
        serde_json::json!([{ "op": "add", "index": 3, "kind": "highpass", "params": { "frequency": 200.0 } }]),
        serde_json::json!([{ "op": "set_params", "index": 0, "kind": "pink_noise", "params": {} }]),
        serde_json::json!([{ "op": "set_params", "index": 0, "kind": "white_noise", "params": { "level": 0.5 } }]),
        serde_json::json!([{ "op": "set_params", "index": 2, "kind": "lowpass", "params": { "frequency": 2000.0 } }]),
    ] {
        assert!(edits(json).and_then(|edits| base.updated(edits)).is_err());
    }
}
