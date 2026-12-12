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
    let mut named = BTreeMap::new();
    let chain = effects
        .into_iter()
        .map(|entry| {
            let kind = serde_json::to_value(entry.params).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned();
            let name = std::iter::once(kind.clone())
                .chain((2..).map(|n| format!("{kind}_{n}")))
                .find(|name| !named.contains_key(name))
                .unwrap();
            named.insert(name.clone(), entry);
            name
        })
        .collect();
    SignalParameters {
        name: "test".to_owned(),
        sources: vec![],
        effects: named,
        chain,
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
    let crushed = preset(vec![entry(crush4())]);
    let chain_cases = [
        SignalParameters {
            chain: vec!["bitcrush".to_owned(), "bitcrush".to_owned()],
            ..crushed.clone()
        },
        SignalParameters {
            chain: vec!["missing".to_owned()],
            ..crushed.clone()
        },
        SignalParameters {
            effects: [("bad name".to_owned(), entry(crush4()))].into(),
            chain: vec![],
            ..crushed
        },
    ];
    for case in cases.into_iter().chain(source_cases).chain(chain_cases) {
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
    let edits = |json: serde_json::Value| -> anyhow::Result<Vec<EffectEdit>> {
        Ok(serde_json::from_value(json)?)
    };
    let (edited, change) = base
        .updated(
            edits(serde_json::json!([
                { "op": "add", "index": 1, "name": "highpass_new", "kind": "highpass", "params": { "frequency": 200.0 } },
                { "op": "set_params", "index": 0, "kind": "bitcrush", "params": { "bits": 4 } },
                { "op": "remove", "index": 0 },
                { "op": "add", "index": 2, "name": "bitcrush_new", "kind": "bitcrush", "params": { "bits": 4 } },
                { "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(change, PresetChange::Structure);
    assert_eq!(
        edited.chained().cloned().collect::<Vec<_>>(),
        vec![entry(highpass(200.0)), entry(crush(4))]
    );
    let (_, change) = edited
        .updated(
            edits(serde_json::json!([
                { "op": "set_params", "index": 1, "mix": 0.5, "kind": "bitcrush", "params": { "bits": 2 } },
            ]))
            .unwrap(),
        )
        .unwrap();
    let mixed = EffectEntry {
        mix: 0.5,
        ..entry(crush(2))
    };
    assert_eq!(change, PresetChange::Params(vec![(1, mixed)]));
    let too_loud = base
        .updated(
            edits(serde_json::json!([
                { "op": "set_params", "index": 0, "kind": "bitcrush", "params": { "bits": 20 } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{too_loud:#}").contains("effects.bitcrush.params.bits"));
    let (loaded, change) = base
        .updated(
            edits(serde_json::json!([
                { "op": "replace", "index": 0, "name": "highpass_new", "kind": "highpass", "params": { "frequency": 200.0 } },
                { "op": "remove", "index": 1 },
                { "op": "remove", "index": 1 },
            ]))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(change, PresetChange::Structure);
    assert_eq!(
        loaded.chained().cloned().collect::<Vec<_>>(),
        vec![entry(highpass(200.0))]
    );
    let second_fails = base
        .updated(
            edits(serde_json::json!([
                { "op": "remove", "index": 0 },
                { "op": "replace", "index": 2, "name": "highpass_new", "kind": "highpass", "params": { "frequency": 200.0 } },
            ]))
            .unwrap(),
        )
        .unwrap_err();
    assert!(format!("{second_fails:#}").contains("edit 1"));
    for json in [
        serde_json::json!([{ "op": "add", "index": 3, "name": "highpass_new", "kind": "highpass", "params": { "frequency": 200.0 } }]),
        serde_json::json!([{ "op": "set_params", "index": 0, "kind": "bitcrush", "params": {} }]),
        serde_json::json!([{ "op": "set_params", "index": 0, "kind": "highpass", "params": { "frequency": 200.0 } }]),
        serde_json::json!([{ "op": "set_params", "index": 2, "kind": "lowpass", "params": { "frequency": 2000.0 } }]),
    ] {
        assert!(edits(json).and_then(|edits| base.updated(edits)).is_err());
    }
}
