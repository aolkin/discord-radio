use super::*;
use crate::audio::dsp::EmptyParams;
use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
use crate::audio::dsp::sources::SourceParams;

fn entry(params: EffectParams) -> EffectEntry {
    EffectEntry { mix: 1.0, params }
}

fn preset(effects: Vec<EffectEntry>) -> SignalParameters {
    SignalParameters {
        name: "test".to_owned(),
        sources: vec![],
        effects,
    }
}

fn crush(bits: u8) -> EffectParams {
    EffectParams::Bitcrush(BitcrushParams { bits })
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
    let crush4 = || crush(4);
    let with_sources = |sources: Vec<(SourceParams, f32)>| SignalParameters {
        sources: sources
            .into_iter()
            .map(|(params, level)| SourceEntry { params, level })
            .collect(),
        ..preset(vec![])
    };
    let cases = [
        vec![entry(lowpass(24000.0))],
        vec![entry(highpass(0.0))],
        vec![entry(EffectParams::Dropout(DropoutParams {
            probability: 0.5,
            min_ms: 100.0,
            max_ms: 50.0,
        }))],
        vec![entry(EffectParams::Bitcrush(BitcrushParams { bits: 0 }))],
        vec![entry(crush(20))],
        vec![EffectEntry {
            mix: 1.5,
            ..entry(crush(4))
        }],
        (0..17).map(|_| entry(crush4())).collect(),
    ]
    .map(preset);
    let source_cases = [with_sources(vec![(
        SourceParams::WhiteNoise(EmptyParams {}),
        2.5,
    )])];
    for case in cases.into_iter().chain(source_cases) {
        assert!(case.validate().is_err());
    }
    let report = with_sources(vec![
        (SourceParams::PinkNoise(EmptyParams {}), 0.5),
        (SourceParams::BrownNoise(EmptyParams {}), 2.5),
        (SourceParams::PinkNoise(EmptyParams {}), 0.5),
    ])
    .validate()
    .unwrap_err()
    .to_string();
    assert!(report.contains("sources[1].level"));
    assert!(
        with_sources(vec![
            (SourceParams::BrownNoise(EmptyParams {}), 0.5),
            (SourceParams::WhiteNoise(EmptyParams {}), 0.0),
        ])
        .validate()
        .is_ok()
    );
}

#[test]
fn live_edits_apply_as_one_transaction() {
    let base = preset(vec![entry(crush(8)), entry(lowpass(4000.0))]);
    let edits = |json: serde_json::Value| -> anyhow::Result<Vec<SignalEdit>> {
        Ok(serde_json::from_value(json)?)
    };
    let edited = base
        .updated(
            &edits(serde_json::json!([
                { "target": "effects", "op": "add", "index": 1, "entry": { "kind": "highpass", "params": { "frequency": 200.0 } } },
                { "target": "effects", "op": "set", "index": 0, "entry": { "kind": "bitcrush", "params": { "bits": 4 } } },
                { "target": "effects", "op": "remove", "index": 0 },
                { "target": "effects", "op": "add", "index": 2, "entry": { "kind": "bitcrush", "params": { "bits": 4 } } },
                { "target": "effects", "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(
        edited.effects,
        vec![entry(highpass(200.0)), entry(crush(4))]
    );
    let mixed = edited
        .updated(
            &edits(serde_json::json!([
                { "target": "effects", "op": "set", "index": 1, "entry": { "mix": 0.5, "kind": "bitcrush", "params": { "bits": 2 } } },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(
        mixed.effects[1],
        EffectEntry {
            mix: 0.5,
            ..entry(crush(2))
        }
    );
    let too_loud = base
        .updated(
            &edits(serde_json::json!([
                { "target": "effects", "op": "set", "index": 0, "entry": { "kind": "bitcrush", "params": { "bits": 20 } } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{too_loud:#}").contains("effects[0].params.bits"));
    let loaded = base
        .updated(
            &edits(serde_json::json!([
                { "target": "effects", "op": "replace", "index": 0, "entry": { "kind": "highpass", "params": { "frequency": 200.0 } } },
                { "target": "effects", "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(loaded.effects, vec![entry(highpass(200.0))]);
    let second_fails = base
        .updated(
            &edits(serde_json::json!([
                { "target": "effects", "op": "remove", "index": 0 },
                { "target": "effects", "op": "replace", "index": 1, "entry": { "kind": "highpass", "params": { "frequency": 200.0 } } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{second_fails:#}").contains("edit 1"));
    for json in [
        serde_json::json!([{ "target": "effects", "op": "add", "index": 3, "entry": { "kind": "highpass", "params": { "frequency": 200.0 } } }]),
        serde_json::json!([{ "target": "effects", "op": "set", "index": 0, "entry": { "kind": "bitcrush", "params": {} } }]),
        serde_json::json!([{ "target": "effects", "op": "set", "index": 0, "entry": { "kind": "highpass", "params": { "frequency": 200.0 } } }]),
        serde_json::json!([{ "target": "effects", "op": "set", "index": 2, "entry": { "kind": "lowpass", "params": { "frequency": 2000.0 } } }]),
        serde_json::json!([{ "target": "effects", "op": "remove", "index": 2 }]),
    ] {
        assert!(edits(json).and_then(|edits| base.updated(&edits)).is_err());
    }
}
