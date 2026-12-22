use crate::audio::SAMPLE_RATE;
use crate::audio::dsp::filter::FILTER_HZ;
use crate::audio::frame::Frame;
use crate::logging::LogThrottle;
use realfft::RealToComplex;
use realfft::num_complex::Complex;
use std::ops::Range;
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
// Larger separates low notes better but blurs fast hits and makes every chunk's FFT cost
// more. Now about 43 ms (23.4 Hz bins). Must be at least FRAME_SIZE.
const WINDOW_SIZE: usize = 2048;
// How far a slow client can fall behind (16 × 20 ms) before it skips frames.
const CHANNEL_CAPACITY: usize = 16;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

// One frame per audio chunk: sequence (u32 LE), RMS left and right, peak left and right,
// then BANDS band levels, low to high. Each level is one byte from quantize_db.
pub type AnalysisFrame = Arc<[u8]>;

pub fn band_edges_hz() -> [f32; BANDS + 1] {
    let (low, high) = FILTER_HZ;
    std::array::from_fn(|i| low * (high / low).powf(i as f32 / BANDS as f32))
}

fn quantize_db(db: f32) -> u8 {
    ((db - DB_FLOOR) / -DB_FLOOR)
        .clamp(0.0, 1.0)
        .mul_add(255.0, 0.5) as u8
}

// Amplitude ratios use 20·log10; power ratios (band levels) use 10·log10.
fn quantize_amplitude(amplitude: f32) -> u8 {
    quantize_db(20.0 * amplitude.log10())
}

// Per audio chunk: measures RMS and peak per channel, then runs a Hann-windowed FFT over
// the latest WINDOW_SIZE mono samples and sums bin power into BANDS log-spaced bands,
// quantizing every level to a byte. Skips the work when no client is listening.
pub struct AnalysisOutput {
    pub stream: broadcast::Sender<AnalysisFrame>,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    history: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    band_bins: [Range<usize>; BANDS],
    power_scale: f32,
    sequence: u32,
    warnings: LogThrottle,
}

impl AnalysisOutput {
    pub fn new() -> Self {
        let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(WINDOW_SIZE);
        // Hann window, which limits leakage of each frequency into neighboring bins.
        let window: Vec<f32> = (0..WINDOW_SIZE)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW_SIZE as f32).cos())
            .collect();
        // Undoes the window gain and the one-sided spectrum split, so a full-scale sine reads
        // 0 dBFS in its peak bin.
        let amplitude_scale = 2.0 / window.iter().sum::<f32>();
        let bin_hz = SAMPLE_RATE as f32 / WINDOW_SIZE as f32;
        let edges = band_edges_hz();
        let band_bins = std::array::from_fn(|band| {
            let start = (edges[band] / bin_hz).round() as usize;
            let end = ((edges[band + 1] / bin_hz).round() as usize).max(start + 1);
            start..end
        });
        Self {
            stream: broadcast::channel(CHANNEL_CAPACITY).0,
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            history: vec![0.0; WINDOW_SIZE],
            band_bins,
            power_scale: amplitude_scale * amplitude_scale,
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
        self.history.copy_within(chunk.len().., 0);
        let tail = WINDOW_SIZE - chunk.len();
        for (slot, frame) in self.history[tail..].iter_mut().zip(chunk) {
            *slot = (frame[0] + frame[1]) * 0.5;
        }
        for ((input, sample), weight) in self.input.iter_mut().zip(&self.history).zip(&self.window)
        {
            *input = sample * weight;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)?;

        let mut frame = Vec::with_capacity(8 + BANDS);
        frame.extend_from_slice(&self.sequence.to_le_bytes());
        for channel in 0..2 {
            let power = chunk.iter().map(|f| f[channel] * f[channel]).sum::<f32>();
            frame.push(quantize_amplitude((power / chunk.len() as f32).sqrt()));
        }
        for channel in 0..2 {
            let peak = chunk.iter().map(|f| f[channel].abs()).fold(0.0, f32::max);
            frame.push(quantize_amplitude(peak));
        }
        for bins in &self.band_bins {
            let power = self.spectrum[bins.clone()]
                .iter()
                .map(Complex::norm_sqr)
                .sum::<f32>();
            frame.push(quantize_db(10.0 * (power * self.power_scale).log10()));
        }
        Ok(frame.into())
    }
}
