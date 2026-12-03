use crate::audio::dsp::frame::Frame;

pub trait FrameSource {
    fn next_frame(&mut self) -> Frame;
}

impl<T: Iterator<Item = Frame>> FrameSource for T {
    fn next_frame(&mut self) -> Frame {
        self.next().unwrap_or_default()
    }
}