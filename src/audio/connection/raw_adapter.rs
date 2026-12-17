use crate::audio::processor::{AudioProcessor, FRAME_SIZE};
use crate::audio::{SAMPLE_RATE, frames_to_duration};
use crate::logging::LogThrottle;
use async_trait::async_trait;
use songbird::events::{Event, EventContext, EventHandler, TrackEvent};
use songbird::input::RawAdapter;
use songbird::input::core::io::MediaSource;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::Span;

const CHANNELS: u16 = 2;
const WARN_INTERVAL: Duration = Duration::from_secs(5);
const FRAME_BYTES: usize = CHANNELS as usize * size_of::<f32>();
const CHUNK_BYTES: usize = FRAME_SIZE * FRAME_BYTES;

const CHUNK_DURATION: Duration = frames_to_duration(FRAME_SIZE as u64);

pub struct ProcessedAudioAdapter {
    processor: Arc<RwLock<AudioProcessor>>,
    guild_id: u64,
    span: Span,
}

impl ProcessedAudioAdapter {
    /// Create a new adapter with an existing processor
    pub fn new(processor: Arc<RwLock<AudioProcessor>>, guild_id: u64, span: Span) -> Self {
        Self {
            processor,
            guild_id,
            span,
        }
    }

    pub async fn start(self, call: Arc<tokio::sync::Mutex<songbird::Call>>) {
        let reader = AudioChannelReader::new(self.processor, self.guild_id, self.span.clone());

        // Create RawAdapter for Songbird (expects interleaved f32 PCM)
        let raw_input = RawAdapter::new(reader, SAMPLE_RATE, CHANNELS as u32);

        // Play the input through Songbird
        {
            let mut call_guard = call.lock().await;
            let handle = call_guard.play_input(raw_input.into());
            let _ = handle.add_event(
                Event::Track(TrackEvent::Error),
                TrackErrorLogger { span: self.span },
            );
        }
    }
}

struct TrackErrorLogger {
    span: Span,
}

#[async_trait]
impl EventHandler for TrackErrorLogger {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        let _entered = self.span.enter();
        if let EventContext::Track(tracks) = ctx {
            for (state, _) in *tracks {
                tracing::warn!("Voice track failed: {:?}", state.playing);
            }
        }
        None
    }
}

/// Reader that generates PCM data on-demand when Songbird requests it
struct AudioChannelReader {
    processor: Arc<RwLock<AudioProcessor>>,
    buffer: Box<[u8]>,
    position: usize,
    baseline: Option<(Instant, u64)>,
    total_frames_generated: u64,
    guild_id: u64,
    span: Span,
    drift_warnings: LogThrottle,
    locked_warnings: LogThrottle,
}

impl AudioChannelReader {
    fn new(processor: Arc<RwLock<AudioProcessor>>, guild_id: u64, span: Span) -> Self {
        Self {
            processor,
            buffer: vec![0; CHUNK_BYTES].into_boxed_slice(),
            position: CHUNK_BYTES,
            baseline: None,
            total_frames_generated: 0,
            guild_id,
            span,
            drift_warnings: LogThrottle::new(WARN_INTERVAL),
            locked_warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    fn generate_audio_chunk(&mut self) {
        let now = Instant::now();

        let (baseline_time, baseline_frames) = *self
            .baseline
            .get_or_insert((now, self.total_frames_generated));
        let elapsed = now.duration_since(baseline_time);
        let generated = frames_to_duration(self.total_frames_generated - baseline_frames);

        let drift = elapsed.abs_diff(generated);
        if drift > 2 * CHUNK_DURATION {
            if let Some(metrics) = crate::metrics::get() {
                metrics.record_audio_drift(self.guild_id, drift);
            }
            if let Some(suppressed) = self.drift_warnings.allow() {
                tracing::warn!(
                    suppressed,
                    "Audio generation drifted from real time: {:.2}ms, total_frames: {}",
                    (elapsed.as_secs_f64() - generated.as_secs_f64()) * 1000.0,
                    self.total_frames_generated
                );
            }
            self.baseline = Some((now, self.total_frames_generated));
        }

        match self.processor.try_write() {
            Ok(mut processor) => {
                let frames = processor.process_next_chunk();
                self.total_frames_generated += frames.len() as u64;

                for (bytes, frame) in self
                    .buffer
                    .as_chunks_mut::<FRAME_BYTES>()
                    .0
                    .iter_mut()
                    .zip(frames)
                {
                    bytes[..4].copy_from_slice(&frame[0].to_le_bytes());
                    bytes[4..].copy_from_slice(&frame[1].to_le_bytes());
                }
            }
            Err(_) => {
                if let Some(metrics) = crate::metrics::get() {
                    metrics.record_audio_silent_chunk(self.guild_id);
                }
                if let Some(suppressed) = self.locked_warnings.allow() {
                    tracing::warn!(
                        suppressed,
                        "Audio processor locked during generation, returning silence for {:?}",
                        CHUNK_DURATION
                    );
                }
                self.buffer.fill(0);
            }
        }

        self.position = 0;
    }
}

impl Read for AudioChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // If we've consumed the current buffer, generate more audio
        let span = self.span.clone();
        let _entered = span.enter();
        if self.position >= self.buffer.len() {
            self.generate_audio_chunk();
        }

        // Copy available data to output buffer
        let available = self.buffer.len() - self.position;
        let to_copy = available.min(buf.len());

        buf[..to_copy].copy_from_slice(&self.buffer[self.position..self.position + to_copy]);
        self.position += to_copy;

        Ok(to_copy)
    }
}

impl Seek for AudioChannelReader {
    fn seek(&mut self, _pos: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "seeking is not supported",
        ))
    }
}

impl MediaSource for AudioChannelReader {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None // Infinite stream
    }
}
