mod loudness;
mod peak;
mod spectrum;

use crate::audio::frame::Frame;
use crate::logging::LogThrottle;
use loudness::rms;
use peak::peak;
use spectrum::Spectrum;
pub use spectrum::band_edges_hz;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

// More bands give finer frequency detail and a byte more per frame each. Bands are
// log-spaced across FILTER_HZ (about a third of an octave each); below about 100 Hz a band
// is narrower than one FFT bin, so neighboring low bands show the same level.
pub const BANDS: usize = 32;
// Lower shows quieter detail but makes each of the 255 steps coarser (now about 0.3 dB);
// anything below it shows as silence.
pub const DB_FLOOR: f32 = -80.0;
// How far a slow client can fall behind (16 × 20 ms) before it skips frames.
const CHANNEL_CAPACITY: usize = 16;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

// One frame per audio chunk: sequence (u32 LE), RMS left and right, peak left and right,
// then BANDS band levels, low to high. Each level is one byte from quantize_db.
pub type AnalysisFrame = Arc<[u8]>;

pub fn quantize_db(db: f32) -> u8 {
    ((db - DB_FLOOR) / -DB_FLOOR)
        .clamp(0.0, 1.0)
        .mul_add(255.0, 0.5) as u8
}

// Amplitude ratios use 20·log10; power ratios (band levels) use 10·log10.
fn quantize_amplitude(amplitude: f32) -> u8 {
    quantize_db(20.0 * amplitude.log10())
}

// Per audio chunk: RMS and peak of each channel, and band levels of the (L+R)/2 mix, each
// quantized to a byte. Skips the work when no client is listening.
pub struct AnalysisOutput {
    pub stream: broadcast::Sender<AnalysisFrame>,
    spectrum: Spectrum,
    sequence: u32,
    warnings: LogThrottle,
}

impl AnalysisOutput {
    pub fn new() -> Self {
        Self {
            stream: broadcast::channel(CHANNEL_CAPACITY).0,
            spectrum: Spectrum::new(),
            sequence: 0,
            warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    pub fn send(&mut self, chunk: &[Frame]) {
        // Advances on every chunk, including unsent ones, so gaps show dropped frames.
        self.sequence = self.sequence.wrapping_add(1);
        if self.stream.receiver_count() == 0 {
            return;
        }
        match self.analyze(chunk) {
            Ok(frame) => {
                let _ = self.stream.send(frame);
            }
            Err(e) => {
                if let Some(suppressed) = self.warnings.allow() {
                    tracing::error!(suppressed, "Audio analysis error: {e:#}");
                }
            }
        }
    }

    fn analyze(&mut self, chunk: &[Frame]) -> anyhow::Result<AnalysisFrame> {
        let channel = |index: usize| chunk.iter().map(move |frame| frame[index]);
        let bands = self
            .spectrum
            .bands(chunk.iter().map(|frame| frame.to_mono()))?;
        let mut frame = Vec::with_capacity(8 + BANDS);
        frame.extend_from_slice(&self.sequence.to_le_bytes());
        frame.extend([0, 1].map(|index| quantize_amplitude(rms(channel(index)))));
        frame.extend([0, 1].map(|index| quantize_amplitude(peak(channel(index)))));
        frame.extend_from_slice(&bands);
        Ok(frame.into())
    }
}
