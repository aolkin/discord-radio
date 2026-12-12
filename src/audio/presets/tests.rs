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
