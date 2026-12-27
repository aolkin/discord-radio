use crate::audio::frame::Frame;
use crate::audio::frames_to_duration;
use crate::audio::processor::FRAME_SIZE;
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

pub const COLUMN_MS: u64 = frames_to_duration(FRAME_SIZE as u64).as_millis() as u64;
pub const CAPACITY: usize = 60 * 60 * 1000 / COLUMN_MS as usize;
// Generation that falls this far behind the wall clock counts as a pause. Smaller delays are
// caught up by the audio clock.
const PAUSE_MS: u64 = 500;

// Left min, left max, right min, right max of one audio chunk, with -1.0..1.0 as -127..127.
type Column = [i8; 4];

fn column(chunk: &[Frame]) -> Column {
    let mut peaks = [[0.0_f32; 2]; 2];
    if let Some(first) = chunk.first() {
        peaks = [[first[0]; 2], [first[1]; 2]];
    }
    for frame in chunk {
        for (channel, [min, max]) in peaks.iter_mut().enumerate() {
            *min = min.min(frame[channel]);
            *max = max.max(frame[channel]);
        }
    }
    let [[left_min, left_max], [right_min, right_max]] = peaks;
    [left_min, left_max, right_min, right_max].map(|sample| (sample * 127.0).round() as i8)
}

// The wall clock time of one column. Each later column is COLUMN_MS after the one before,
// until the next anchor.
struct Anchor {
    index: u64,
    unix_ms: u64,
}

impl Anchor {
    fn time_of(&self, index: u64) -> u64 {
        self.unix_ms + (index - self.index) * COLUMN_MS
    }
}

#[derive(Default)]
pub struct WaveformHistory {
    columns: VecDeque<Column>,
    // The index of the next column, counting every column ever pushed.
    end: u64,
    anchors: VecDeque<Anchor>,
}

impl WaveformHistory {
    fn first_index(&self) -> u64 {
        self.end - self.columns.len() as u64
    }

    fn push(&mut self, column: Column, unix_ms: u64) {
        let paused = self
            .anchors
            .back()
            .is_none_or(|anchor| unix_ms > anchor.time_of(self.end) + PAUSE_MS);
        if paused {
            self.anchors.push_back(Anchor {
                index: self.end,
                unix_ms,
            });
        }
        if self.columns.len() == CAPACITY {
            self.columns.pop_front();
        }
        self.columns.push_back(column);
        self.end += 1;

        let first = self.first_index();
        while self
            .anchors
            .get(1)
            .is_some_and(|anchor| anchor.index <= first)
        {
            self.anchors.pop_front();
        }
    }

    // The columns from `next` on, and moves `next` past them. One message per run of columns
    // that is continuous in time: the first column's index and Unix time in milliseconds (both
    // u64, little-endian), then the columns.
    pub fn messages_since(&self, next: &mut u64) -> Vec<Vec<u8>> {
        let first = self.first_index();
        let from = (*next).max(first);
        *next = self.end;
        let run_ends = self
            .anchors
            .iter()
            .skip(1)
            .map(|anchor| anchor.index)
            .chain([self.end]);
        self.anchors
            .iter()
            .zip(run_ends)
            .filter(|(_, run_end)| *run_end > from)
            .map(|(anchor, run_end)| {
                let start = from.max(anchor.index);
                let columns = self
                    .columns
                    .range((start - first) as usize..(run_end - first) as usize);
                let mut message = Vec::with_capacity(16 + columns.len() * size_of::<Column>());
                message.extend_from_slice(&start.to_le_bytes());
                message.extend_from_slice(&anchor.time_of(start).to_le_bytes());
                message.extend(columns.flatten().map(|&peak| peak as u8));
                message
            })
            .collect()
    }
}

// Records the peaks of every audio chunk, whether or not a client is listening.
pub struct WaveformOutput {
    pub history: watch::Sender<WaveformHistory>,
}

impl WaveformOutput {
    pub fn new() -> Self {
        Self {
            history: watch::Sender::new(WaveformHistory::default()),
        }
    }

    pub fn send(&self, chunk: &[Frame]) {
        let column = column(chunk);
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        self.history
            .send_modify(|history| history.push(column, unix_ms));
    }
}

#[cfg(test)]
mod tests;
