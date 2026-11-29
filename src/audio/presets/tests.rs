use super::*;
use crate::audio::dsp::effects::bitcrush::BitcrushParams;
use crate::audio::dsp::effects::dropout::DropoutParams;
use crate::audio::dsp::effects::highpass::HighpassParams;
use crate::audio::dsp::effects::noise::{NoiseColor, NoiseParams};

fn entry(name: &str, effect: Box<dyn EffectParams>) -> EffectEntry {
    EffectEntry {
        name: name.to_owned(),
        effect,
    }
}

fn preset(effects: Vec<EffectEntry>) -> SignalParameters {
    SignalParameters {
        name: "test".to_owned(),
        effects,
    }
}

fn noise(color: NoiseColor, level: f32) -> Box<dyn EffectParams> {
    Box::new(NoiseParams { color, level })
}

fn highpass(frequency: f32) -> Box<dyn EffectParams> {
    Box::new(HighpassParams { frequency })
}

fn lowpass(frequency: f32) -> Box<dyn EffectParams> {
    Box::new(LowpassParams { frequency })
}

#[test]
fn validate_rejects_values_that_break_the_dsp() {
    let weak: SignalParameters =
        serde_json::from_str(include_str!("../default_presets/weak_signal.json")).unwrap();
    assert!(weak.validate().is_ok());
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
            Box::new(DropoutParams {
                probability: 0.5,
                min_ms: 100.0,
                max_ms: 50.0,
            }),
        )],
        vec![entry("bitcrush", Box::new(BitcrushParams { bits: 0 }))],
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

#[test]
fn interpolate_pairs_effects_by_name() {
    let from = preset(vec![
        entry("hiss", noise(NoiseColor::Pink, 1.0)),
        entry("gone", highpass(220.0)),
        entry("filter", lowpass(4000.0)),
    ]);
    let to = preset(vec![
        entry("filter", lowpass(2000.0)),
        entry("hiss", noise(NoiseColor::White, 0.5)),
        entry("new", highpass(420.0)),
    ]);
    assert_eq!(
        from.interpolate(&to, 0.5).effects,
        vec![
            entry("hiss", noise(NoiseColor::Pink, 0.5)),
            entry("gone", highpass(120.0)),
            entry("filter", lowpass(3000.0)),
            entry("hiss", noise(NoiseColor::White, 0.25)),
            entry("new", highpass(220.0)),
        ]
    );
}
