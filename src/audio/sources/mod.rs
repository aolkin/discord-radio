use crate::audio::frame::Frame;
use std::time::Duration;

pub mod file;
pub mod track;

pub trait Seekable {
    fn seek(&mut self, position: Duration) -> anyhow::Result<()>;
    fn reset(&mut self);
}

pub trait AudioSource: Send + Sync + Iterator<Item = Frame> + Seekable {
    /// Returns the time spent reading the file during playback since the last
    /// call.
    fn take_read_time(&mut self) -> Duration;
}
