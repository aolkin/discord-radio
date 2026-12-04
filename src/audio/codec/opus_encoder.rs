use crate::audio::SAMPLE_RATE;
use crate::audio::frame::Frame;
use crate::logging::LogThrottle;
use opus::{Application, Bitrate, Channels, Encoder};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::{self, Receiver};

const FRAME_SIZE: usize = 960; // 20ms at 48kHz
const BITRATE: Bitrate = Bitrate::Bits(64000); // 64 kbps for good quality voice
const MAX_PACKET_SIZE: usize = 4000; // max size ~4000 bytes is plenty for our use
const WARN_INTERVAL: Duration = Duration::from_secs(5);
const CHANNEL_CAPACITY: usize = 16; // Buffer up to 16 chunks (320ms at 20ms per chunk)

/// Opus encoder wrapper for converting PCM frames to Opus packets
pub struct OpusEncoder {
    encoder: Arc<parking_lot::Mutex<Encoder>>,
}

impl OpusEncoder {
    /// Create a new Opus encoder configured for stereo audio at 48kHz
    pub fn new() -> Result<Self, opus::Error> {
        let mut encoder = Encoder::new(SAMPLE_RATE, Channels::Stereo, Application::Audio)?;
        encoder.set_bitrate(BITRATE)?;

        Ok(Self {
            encoder: Arc::new(parking_lot::Mutex::new(encoder)),
        })
    }

    /// Encode a chunk of PCM frames to Opus
    /// Takes stereo f32 samples and returns an Opus packet
    pub fn encode(&self, frames: &[Frame]) -> Result<Vec<u8>, opus::Error> {
        if frames.len() != FRAME_SIZE {
            tracing::warn!(
                "Opus encoder expected {} frames but got {}",
                FRAME_SIZE,
                frames.len()
            );
        }

        let mut interleaved = Vec::with_capacity(frames.len() * 2);
        for frame in frames {
            interleaved.push(frame[0]);
            interleaved.push(frame[1]);
        }

        // Encode to opus packet
        let mut output = vec![0u8; MAX_PACKET_SIZE];
        let mut encoder = self.encoder.lock();
        let len = encoder.encode_float(&interleaved, &mut output)?;

        output.truncate(len);
        Ok(output)
    }
}

impl Default for OpusEncoder {
    fn default() -> Self {
        Self::new().expect("Failed to create Opus encoder")
    }
}

pub struct OpusOutput {
    encoder: OpusEncoder,
    stream: broadcast::Sender<Vec<u8>>,
    encode_warnings: LogThrottle,
}

impl OpusOutput {
    pub fn new() -> Self {
        Self {
            encoder: OpusEncoder::default(),
            stream: broadcast::channel(CHANNEL_CAPACITY).0,
            encode_warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    pub fn subscribe(&self) -> Receiver<Vec<u8>> {
        self.stream.subscribe()
    }

    pub fn listener_count(&self) -> usize {
        self.stream.receiver_count()
    }

    pub fn send(&mut self, chunk: &[Frame]) {
        if self.stream.receiver_count() > 0
            && let Err(e) = self
                .encoder
                .encode(chunk)
                .map(|packet| self.stream.send(packet))
            && let Some(suppressed) = self.encode_warnings.allow()
        {
            tracing::error!(suppressed, "Opus encoding error: {e:#}");
        }
    }
}

impl Default for OpusOutput {
    fn default() -> Self {
        Self::new()
    }
}
