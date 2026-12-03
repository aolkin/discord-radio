use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::sources::{Frame, FrameGenerator, FrameSource};

pub struct Scaled<'a, T> {
    pub item: &'a mut T,
    pub gain: f32,
}

impl<'a, T> Scaled<'a, T> {
    fn scale_frame(&self, frame: [f32; 2]) -> [f32; 2] {
        [frame[0] * self.gain, frame[1] * self.gain]
    }
}

impl<T: FrameProcessor> FrameProcessor for Scaled<'_, T> {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let frame = self.item.process_frame(frame);
        self.scale_frame(frame)
    }
}

impl<T: FrameGenerator> FrameGenerator for Scaled<'_, T> {
    fn next(&mut self) -> [f32; 2] {
        let frame = self.item.next();
        self.scale_frame(frame)
    }
}

impl<T: FrameSource> FrameSource for Scaled<'_, T> {
    fn next_frame(&mut self) -> Frame {
        let frame = self.item.next_frame();
        frame * self.gain
    }
}

pub trait Scalable: Sized {
    fn scale(&mut self, gain: f32) -> Scaled<'_, Self>;
}

impl<T> Scalable for T {
    fn scale(&mut self, gain: f32) -> Scaled<'_, Self> {
        Scaled { item: self, gain }
    }
}
