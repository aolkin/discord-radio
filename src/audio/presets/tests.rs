use super::*;
use crate::audio::dsp::EmptyParams;
use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::chain::SignalChain;
use crate::audio::dsp::effects::EffectParams;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::lowpass::LowpassParams;
use crate::audio::dsp::sources::SourceParams;
use crate::audio::frame::Frame;
use crate::audio::processor::AudioProcessor;
use crate::bucket::registry::RegistryEntry;
use garde::Validate;
use std::time::Duration;

fn entry(params: EffectParams) -> EffectEntry {
    EffectEntry { mix: 1.0, params }
}

fn preset(effects: Vec<EffectEntry>) -> SignalParameters {
    let chain: Vec<String> = (0..effects.len()).map(|i| format!("effect_{i}")).collect();
    let named = chain.iter().cloned().zip(effects).collect();
    SignalParameters {
        name: "test".to_owned(),
        sources: BTreeMap::new(),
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
            .enumerate()
            .map(|(index, (params, level))| {
                (format!("noise_{index}"), SourceEntry { params, level })
            })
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
            chain: vec!["effect_0".to_owned(), "effect_0".to_owned()],
            ..crushed.clone()
        },
        SignalParameters {
            chain: vec!["missing".to_owned()],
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
    assert!(report.contains("sources.noise_1.level"), "{report}");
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
    let edited =
        |from: &SignalParameters, json: serde_json::Value| -> anyhow::Result<AudioProcessor> {
            let mut processor = AudioProcessor::new();
            processor.start_preset_transition(from.clone(), Duration::ZERO);
            processor.edit_signal(serde_json::from_value(json)?)?;
            Ok(processor)
        };
    let assert_live = |processor: AudioProcessor, expected: &SignalParameters| {
        assert_eq!(processor.sources().entries(), expected.sources);
        assert_same_output(processor.chain().clone(), SignalChain::from(expected));
    };
    let noise = |params, level| SourceEntry { params, level };
    let mixed = EffectEntry {
        mix: 0.5,
        ..entry(crush(4))
    };
    let after_first = SignalParameters {
        sources: [
            (
                "hiss".to_owned(),
                noise(SourceParams::WhiteNoise(EmptyParams {}), 0.2),
            ),
            (
                "rumble".to_owned(),
                noise(SourceParams::BrownNoise(EmptyParams {}), 0.4),
            ),
        ]
        .into(),
        effects: [
            ("highpass".to_owned(), entry(highpass(200.0))),
            ("effect_0".to_owned(), mixed),
            ("effect_1".to_owned(), entry(lowpass(4000.0))),
        ]
        .into(),
        chain: vec!["highpass".to_owned(), "effect_0".to_owned()],
        ..base.clone()
    };
    assert_live(
        edited(
            &base,
            serde_json::json!([
                { "op": "set_effect", "name": "highpass", "kind": "highpass", "params": { "frequency": 200.0 } },
                { "op": "set_source", "name": "hiss", "kind": "white_noise", "params": {}, "level": 0.2 },
                { "op": "set_source", "name": "rumble", "kind": "brown_noise", "params": {}, "level": 0.4 },
                { "op": "set_effect", "name": "effect_0", "mix": 0.5, "kind": "bitcrush", "params": { "bits": 4 } },
                { "op": "set_chain", "chain": ["highpass", "effect_0"] },
            ]),
        )
        .unwrap(),
        &after_first,
    );
    let retyped = SignalParameters {
        sources: [(
            "hiss".to_owned(),
            noise(SourceParams::PinkNoise(EmptyParams {}), 0.6),
        )]
        .into(),
        effects: [
            ("highpass".to_owned(), entry(highpass(200.0))),
            ("effect_0".to_owned(), entry(lowpass(2000.0))),
        ]
        .into(),
        ..after_first.clone()
    };
    assert_live(
        edited(
            &after_first,
            serde_json::json!([
                { "op": "set_effect", "name": "effect_0", "kind": "lowpass", "params": { "frequency": 2000.0 } },
                { "op": "delete_effect", "name": "effect_1" },
                { "op": "set_source", "name": "hiss", "kind": "pink_noise", "params": {}, "level": 0.6 },
                { "op": "delete_source", "name": "rumble" },
                { "op": "delete_source", "name": "missing" },
            ]),
        )
        .unwrap(),
        &retyped,
    );
    for (json, expected) in [
        (
            serde_json::json!([{ "op": "set_effect", "name": "effect_0", "kind": "bitcrush", "params": { "bits": 20 } }]),
            "params.bits",
        ),
        (
            serde_json::json!([{ "op": "set_source", "name": "hiss", "kind": "white_noise", "params": {}, "level": 2.5 }]),
            "level",
        ),
    ] {
        let too_loud = edited(&base, json).err().unwrap();
        assert!(format!("{too_loud:#}").contains(expected));
    }
    let second_fails = edited(
        &base,
        serde_json::json!([
            { "op": "set_source", "name": "hiss", "kind": "white_noise", "params": {}, "level": 0.2 },
            { "op": "set_chain", "chain": ["missing"] },
        ]),
    )
    .err()
    .unwrap();
    assert!(format!("{second_fails:#}").contains("edit 1"));
    let full = (0..=MAX_EFFECTS)
        .map(|n| {
            serde_json::json!({ "op": "set_effect", "name": format!("extra_{n}"), "kind": "bitcrush", "params": { "bits": 4 } })
        })
        .collect::<Vec<_>>();
    for json in [
        serde_json::json!([{ "op": "set_chain", "chain": ["effect_1", "missing"] }]),
        serde_json::json!([{ "op": "set_chain", "chain": ["effect_1", "effect_1"] }]),
        serde_json::json!([{ "op": "set_effect", "name": "effect_0", "kind": "bitcrush", "params": {} }]),
        serde_json::json!([{ "op": "set_source", "name": "hiss", "kind": "white_noise", "params": {} }]),
        serde_json::Value::Array(full),
    ] {
        assert!(edited(&base, json).is_err());
    }
}

fn assert_same_output(mut applied: SignalChain, mut fresh: SignalChain) {
    for step in 0..64 {
        let frame = Frame::mono((step as f32 * 0.37).sin());
        assert_eq!(applied.process_frame(frame), fresh.process_frame(frame));
    }
}
