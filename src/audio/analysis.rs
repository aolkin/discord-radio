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

fn rms(samples: impl ExactSizeIterator<Item = f32>) -> f32 {
    let count = samples.len() as f32;
    (samples.map(|sample| sample * sample).sum::<f32>() / count).sqrt()
}

fn peak(samples: impl Iterator<Item = f32>) -> f32 {
    samples.map(f32::abs).fold(0.0, f32::max)
}

// Band levels of one channel: a Hann-windowed FFT over its latest WINDOW_SIZE samples, with
// bin power summed into BANDS log-spaced bands.
struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    history: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    band_bins: [Range<usize>; BANDS],
    power_scale: f32,
}

impl Spectrum {
    fn new() -> Self {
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
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            history: vec![0.0; WINDOW_SIZE],
            band_bins,
            power_scale: amplitude_scale * amplitude_scale,
        }
    }

    fn bands(
        &mut self,
        samples: impl ExactSizeIterator<Item = f32>,
    ) -> anyhow::Result<[u8; BANDS]> {
        let tail = WINDOW_SIZE - samples.len();
        self.history.copy_within(samples.len().., 0);
        for (slot, sample) in self.history[tail..].iter_mut().zip(samples) {
            *slot = sample;
        }
        for ((input, sample), weight) in self.input.iter_mut().zip(&self.history).zip(&self.window)
        {
            *input = sample * weight;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)?;
        Ok(self.band_bins.each_ref().map(|bins| {
            let power = self.output[bins.clone()]
                .iter()
                .map(Complex::norm_sqr)
                .sum::<f32>();
            quantize_db(10.0 * (power * self.power_scale).log10())
        }))
    }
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
            .bands(chunk.iter().map(|frame| (frame[0] + frame[1]) * 0.5))?;
        let mut frame = Vec::with_capacity(8 + BANDS);
        frame.extend_from_slice(&self.sequence.to_le_bytes());
        frame.extend([0, 1].map(|index| quantize_amplitude(rms(channel(index)))));
        frame.extend([0, 1].map(|index| quantize_amplitude(peak(channel(index)))));
        frame.extend_from_slice(&bands);
        Ok(frame.into())
    }
}
