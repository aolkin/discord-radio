use crate::audio::frame::Frame;

pub fn mix<S: Iterator<Item = Frame>>(sources: &mut Vec<S>) -> Frame {
    let mut mixed = Frame::default();
    sources.retain_mut(|source| match source.next() {
        Some(frame) => {
            mixed += frame;
            true
        }
        None => false,
    });
    mixed
}

pub fn clamp(frame: Frame) -> Frame {
    frame.map_samples(|sample| sample.clamp(-1.0, 1.0))
}
