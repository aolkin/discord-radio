use crate::audio::dsp::effects::bitcrush::Bitcrush;
use crate::audio::dsp::effects::clip::Clip;
use crate::audio::dsp::effects::dropout::Dropout;
use crate::audio::dsp::effects::highpass::Highpass;
use crate::audio::dsp::effects::lowpass::Lowpass;
use crate::audio::dsp::effects::noise::Noise;
use crate::audio::dsp::effects::tremolo::Tremolo;
use crate::audio::dsp::{Effect, FrameProcessor, ambassador_impl_FrameProcessor};
use crate::audio::presets::{EffectEntry, EffectParams, SignalParameters};
use ambassador::Delegate;

macro_rules! effect_processor {
    ($($kind:ident),* $(,)?) => {
        #[derive(Delegate)]
        #[delegate(FrameProcessor)]
        pub enum EffectProcessor {
            $($kind($kind),)*
        }

        impl EffectProcessor {
            fn new(params: &EffectParams) -> Self {
                match params {
                    $(EffectParams::$kind(params) => Self::$kind($kind::new(params)),)*
                }
            }

            fn try_update(&mut self, params: &EffectParams) -> bool {
                match (self, params) {
                    $((Self::$kind(effect), EffectParams::$kind(params)) if effect.accepts(params) => {
                        effect.update(params)
                    })*
                    _ => return false,
                }
                true
            }
        }
    };
}

effect_processor!(Noise, Highpass, Lowpass, Tremolo, Clip, Bitcrush, Dropout);

#[derive(Clone)]
pub struct RadioEffectChain {
    effects: Vec<(String, EffectProcessor)>,
}

impl RadioEffectChain {
    pub fn new(preset: &SignalParameters) -> Self {
        let mut chain = Self {
            effects: Vec::new(),
        };
        chain.update_preset(preset);
        chain
    }

    pub fn update_preset(&mut self, preset: &SignalParameters) {
        // During a fade the preset is an interpolated one: an effect leaving the preset stays in
        // the list until it reaches neutral, and a name that changes kind appears twice (old kind
        // fading out, new kind fading in), so the chain mirrors the list instead of tracking fades.
        let mut previous = std::mem::take(&mut self.effects);
        self.effects = preset
            .effects
            .iter()
            .map(|EffectEntry { name, effect }| {
                // Reusing the processor keeps its state (filter history, LFO phase, noise
                // source), so a param change does not click; anything left unclaimed is dropped.
                let reused = previous
                    .iter_mut()
                    .position(|(old_name, processor)| {
                        old_name == name && processor.try_update(effect)
                    })
                    .map(|index| previous.remove(index).1);
                let processor = reused.unwrap_or_else(|| EffectProcessor::new(effect));
                (name.clone(), processor)
            })
            .collect();
    }
}

impl FrameProcessor for RadioEffectChain {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.effects
            .iter_mut()
            .fold(frame, |frame, (_, processor)| {
                processor.process_frame(frame)
            })
    }
}
