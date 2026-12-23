use super::{BANDS, quantize_db};
use crate::audio::SAMPLE_RATE;
use crate::audio::dsp::filter::FILTER_HZ;
use realfft::RealToComplex;
use realfft::num_complex::Complex;
use std::ops::Range;
use std::sync::Arc;

// Larger separates low notes better but blurs fast hits and makes every chunk's FFT cost
// more. Now about 43 ms (23.4 Hz bins). Must be at least FRAME_SIZE.
const WINDOW_SIZE: usize = 2048;

pub fn band_edges_hz() -> [f32; BANDS + 1] {
    let (low, high) = FILTER_HZ;
    std::array::from_fn(|i| low * (high / low).powf(i as f32 / BANDS as f32))
}

// Band levels of one channel: a Hann-windowed FFT over its latest WINDOW_SIZE samples, with
// bin power summed into BANDS log-spaced bands.
pub struct Spectrum {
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

    pub fn bands(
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
