use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Result, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};
use symphonia::core::io::MediaSource;

thread_local! {
    static READ_TIME: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Total time the current thread has spent in [`TimedFile`] reads and seeks.
pub fn thread_read_time() -> Duration {
    READ_TIME.get()
}

fn timed<T>(operation: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = operation();
    READ_TIME.set(READ_TIME.get() + start.elapsed());
    result
}

pub struct TimedFile(File);

impl TimedFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        File::open(path).map(Self)
    }
}

impl Read for TimedFile {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        timed(|| self.0.read(buf))
    }
}

impl Seek for TimedFile {
    fn seek(&mut self, position: SeekFrom) -> Result<u64> {
        timed(|| self.0.seek(position))
    }
}

impl MediaSource for TimedFile {
    fn is_seekable(&self) -> bool {
        self.0.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.0.byte_len()
    }
}
