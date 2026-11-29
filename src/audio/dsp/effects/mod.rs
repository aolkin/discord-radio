pub mod bitcrush;
pub mod clip;
pub mod dropout;
pub mod highpass;
pub mod lowpass;
pub mod noise;
pub mod tremolo;

use crate::audio::dsp::filter::FilterBounds;
use crate::audio::dsp::{Effect, FrameProcessor};
use crate::audio::lerp::Lerp;
use std::any::Any;
use std::fmt::Debug;

pub trait EffectKind:
    EffectParams + Lerp + Clone + PartialEq + garde::Validate<Context = FilterBounds> + 'static
{
    type Processor: Effect<Params = Self> + Send + Sync + 'static;

    fn neutral(&self) -> Self;

    fn fades_into(&self, _other: &Self) -> bool {
        true
    }
}

pub trait DynEffectKind {
    fn as_any(&self) -> &dyn Any;
    fn clone_box(&self) -> Box<dyn EffectParams>;
    fn eq_dyn(&self, other: &dyn EffectParams) -> bool;
    fn lerp_dyn(&self, other: &dyn EffectParams, t: f32) -> Option<Box<dyn EffectParams>>;
    fn fade_in(&self, t: f32) -> Box<dyn EffectParams>;
    fn processor(&self) -> Box<dyn EffectProcessor>;
    fn validate_dyn(
        &self,
        bounds: &FilterBounds,
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    );
}

impl<T: EffectKind> DynEffectKind for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn clone_box(&self) -> Box<dyn EffectParams> {
        Box::new(self.clone())
    }

    fn eq_dyn(&self, other: &dyn EffectParams) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }

    fn lerp_dyn(&self, other: &dyn EffectParams, t: f32) -> Option<Box<dyn EffectParams>> {
        let other = other
            .as_any()
            .downcast_ref::<T>()
            .filter(|other| self.fades_into(other))?;
        Some(Box::new(self.lerp(other, t)))
    }

    fn fade_in(&self, t: f32) -> Box<dyn EffectParams> {
        Box::new(self.neutral().lerp(self, t))
    }

    fn processor(&self) -> Box<dyn EffectProcessor> {
        Box::new(T::Processor::new(self))
    }

    fn validate_dyn(
        &self,
        bounds: &FilterBounds,
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        garde::Validate::validate_into(self, bounds, parent, report)
    }
}

#[typetag::serde(tag = "kind", content = "params")]
pub trait EffectParams: DynEffectKind + Debug + Send + Sync {}

impl Clone for Box<dyn EffectParams> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

impl garde::Validate for Box<dyn EffectParams> {
    type Context = FilterBounds;

    fn validate_into(
        &self,
        bounds: &FilterBounds,
        parent: &mut dyn FnMut() -> garde::Path,
        report: &mut garde::Report,
    ) {
        self.validate_dyn(bounds, parent, report)
    }
}

pub trait EffectProcessor: FrameProcessor + Send + Sync {
    fn try_update(&mut self, params: &dyn EffectParams) -> bool;
}

impl<E: Effect + Send + Sync> EffectProcessor for E
where
    E::Params: 'static,
{
    fn try_update(&mut self, params: &dyn EffectParams) -> bool {
        match params.as_any().downcast_ref::<E::Params>() {
            Some(params) if self.accepts(params) => {
                self.update(params);
                true
            }
            _ => false,
        }
    }
}
