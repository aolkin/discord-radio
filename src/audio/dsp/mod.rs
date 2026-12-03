use crate::audio::dsp::frame::Frame;
pub mod chain;
pub mod effects;
pub mod filter;
pub mod frame;
pub mod lfo;
pub mod source;

pub trait FrameProcessor {
    fn process_frame(&mut self, frame: Frame) -> Frame;
}

pub trait Configurable: Clone {
    type Params;

    fn new(params: &Self::Params) -> Self;
    fn update(&mut self, params: &Self::Params);
}
