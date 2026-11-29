use crate::audio::SAMPLE_RATE;
use crate::audio::processing::processor::AudioProcessor;
use crate::logging::LogThrottle;
use async_trait::async_trait;
use songbird::events::{Event, EventContext, EventHandler, TrackEvent};
use songbird::input::RawAdapter;
use songbird::input::core::io::MediaSource;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::Span;

const CHANNELS: u16 = 2;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

pub struct ProcessedAudioAdapter {
    processor: Arc<RwLock<AudioProcessor>>,
    span: Span,
}

impl ProcessedAudioAdapter {
    /// Create a new adapter with an existing processor
    pub fn new(processor: Arc<RwLock<AudioProcessor>>, span: Span) -> Self {
        Self { processor, span }
    }

    pub async fn start(
        self,
        call: Arc<tokio::sync::Mutex<songbird::Call>>,
    ) -> Arc<RwLock<AudioProcessor>> {
        let processor = self.processor.clone();

        // Create audio reader that generates on-demand
        // Use a std::sync::Mutex wrapper for the processor to allow sync access from Read::read()
        let sync_processor = Arc::new(Mutex::new(processor.clone()));
        let reader = AudioChannelReader::new(sync_processor, self.span.clone());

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

        processor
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
    processor: Arc<Mutex<Arc<RwLock<AudioProcessor>>>>,
    buffer: Vec<u8>,
    position: usize,
    last_generation_time: Option<Instant>,
    total_frames_generated: u64,
    span: Span,
    drift_warnings: LogThrottle,
    slow_warnings: LogThrottle,
    locked_warnings: LogThrottle,
}

impl AudioChannelReader {
    fn new(processor: Arc<Mutex<Arc<RwLock<AudioProcessor>>>>, span: Span) -> Self {
        Self {
            processor,
            buffer: Vec::new(),
            position: 0,
            last_generation_time: None,
            total_frames_generated: 0,
            span,
            drift_warnings: LogThrottle::new(WARN_INTERVAL),
            slow_warnings: LogThrottle::new(WARN_INTERVAL),
            locked_warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    fn generate_audio_chunk(&mut self) {
        let now = Instant::now();

        // Generate a fixed amount of audio each time (5 chunks = 100ms)
        // This matches Songbird's typical consumption pattern
        const CHUNK_FRAMES: usize = 960;
        const CHUNKS_TO_GENERATE: usize = 5; // 100ms worth of audio
        const EXPECTED_INTERVAL_MS: f64 = 20.0 * CHUNKS_TO_GENERATE as f64;

        // Log timing between chunk generations
        if let Some(last_time) = self.last_generation_time {
            let elapsed_ms = now.duration_since(last_time).as_secs_f64() * 1000.0;
            let drift_ms = elapsed_ms - EXPECTED_INTERVAL_MS;

            // Log if drift is significant (more than 10ms off)
            if drift_ms.abs() > 10.0
                && let Some(suppressed) = self.drift_warnings.allow()
            {
                tracing::warn!(
                    suppressed,
                    "Audio generation timing drift: {:.2}ms elapsed (expected {:.2}ms), drift: {:.2}ms, total_frames: {}",
                    elapsed_ms,
                    EXPECTED_INTERVAL_MS,
                    drift_ms,
                    self.total_frames_generated
                );
            }
        }
        self.last_generation_time = Some(now);

        // Generate audio on-demand, synchronized with Songbird's playback
        let processor_guard = self.processor.lock().unwrap();
        let processor_arc = processor_guard.clone();
        drop(processor_guard);

        // Generate fixed number of chunks for consistent timing
        self.buffer.clear();

        // Lock once for all chunks to ensure consistency
        let generation_start = Instant::now();
        match processor_arc.try_write() {
            Ok(mut processor) => {
                // Generate all chunks with the lock held
                for _ in 0..CHUNKS_TO_GENERATE {
                    let frames = processor.process_next_chunk();
                    self.total_frames_generated += frames.len() as u64;

                    // Convert frames to interleaved f32 samples, then to bytes
                    for frame in frames {
                        self.buffer.extend_from_slice(&frame[0].to_le_bytes());
                        self.buffer.extend_from_slice(&frame[1].to_le_bytes());
                    }
                }

                // Check if we took too long to generate audio
                let total_generation_ms = generation_start.elapsed().as_secs_f64() * 1000.0;
                let expected_duration_ms =
                    (CHUNKS_TO_GENERATE * CHUNK_FRAMES) as f64 / SAMPLE_RATE as f64 * 1000.0;
                if total_generation_ms > expected_duration_ms
                    && let Some(suppressed) = self.slow_warnings.allow()
                {
                    tracing::warn!(
                        suppressed,
                        "Audio generation batch too slow: took {:.2}ms to generate {:.2}ms of audio ({}% real-time)",
                        total_generation_ms,
                        expected_duration_ms,
                        (expected_duration_ms / total_generation_ms * 100.0) as u32
                    );
                }
            }
            Err(_) => {
                // Processor is locked, return silence for entire batch
                if let Some(suppressed) = self.locked_warnings.allow() {
                    tracing::warn!(
                        suppressed,
                        "Audio processor locked during generation, returning silence for {}ms",
                        CHUNKS_TO_GENERATE * 20
                    );
                }
                let silence_frames = CHUNK_FRAMES * CHUNKS_TO_GENERATE;
                for _ in 0..silence_frames {
                    self.buffer.extend_from_slice(&0.0f32.to_le_bytes());
                    self.buffer.extend_from_slice(&0.0f32.to_le_bytes());
                }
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
        // Seeking not supported for live stream
        Ok(0)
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
