mod loudness;
mod spectrum;

use crate::audio::frame::Frame;
use crate::logging::LogThrottle;
use loudness::rms;
use spectrum::Spectrum;
pub use spectrum::band_edges_hz;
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

pub fn quantize_db(db: f32) -> u8 {
    ((db - DB_FLOOR) / -DB_FLOOR)
        .clamp(0.0, 1.0)
        .mul_add(255.0, 0.5) as u8
}

// Amplitude ratios use 20·log10; power ratios (band levels) use 10·log10.
fn quantize_amplitude(amplitude: f32) -> u8 {
    quantize_db(20.0 * amplitude.log10())
}

// Levels of one audio chunk, each one byte from quantize_db.
#[derive(Clone, Copy)]
pub struct AnalysisFrame {
    rms: u8,
    bands: [u8; BANDS],
}

impl AnalysisFrame {
    pub const RMS_OFFSET: usize = 0;
    pub const BANDS_OFFSET: usize = 1;

    pub fn to_bytes(self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::BANDS_OFFSET + BANDS);
        bytes.push(self.rms);
        bytes.extend_from_slice(&self.bands);
        bytes
    }
}

// Per audio chunk: RMS and band levels of the (L+R)/2 mix. Skips the work when no client is
// listening.
pub struct AnalysisOutput {
    pub stream: broadcast::Sender<AnalysisFrame>,
    spectrum: Spectrum,
    warnings: LogThrottle,
}

impl AnalysisOutput {
    pub fn new() -> Self {
        Self {
            stream: broadcast::channel(CHANNEL_CAPACITY).0,
            spectrum: Spectrum::new(),
            warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    pub fn send(&mut self, chunk: &[Frame]) {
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
        let mono = || chunk.iter().map(|frame| frame.to_mono());
        Ok(AnalysisFrame {
            rms: quantize_amplitude(rms(mono())),
            bands: self.spectrum.bands(mono())?,
        })
    }
}
