use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use serde::{Deserialize, Serialize};

#[macro_use]
mod kinds;

pub mod chain;
pub mod effects;
pub mod filter;
pub mod lfo;
pub mod sources;

pub trait FrameProcessor<I = Frame> {
    fn process_frame(&mut self, frame: I) -> Frame;
}

pub trait Configurable: Clone {
    type Params;

    fn new(params: &Self::Params, clock: &FrameCounter) -> Self;
    fn update(&mut self, params: &Self::Params);
}

pub fn stages<S: Configurable>(entries: &[S::Params], clock: &FrameCounter) -> Vec<S> {
    entries.iter().map(|entry| S::new(entry, clock)).collect()
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
pub struct EmptyParams {}

impl<T: Default + Clone> Configurable for T {
    type Params = EmptyParams;

    fn new(_: &Self::Params, _: &FrameCounter) -> Self {
        Self::default()
    }

    fn update(&mut self, _: &Self::Params) {}
}
