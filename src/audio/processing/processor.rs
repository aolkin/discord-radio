use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opus_encoder::OpusEncoder;
use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::chain::RadioEffectChain;
use crate::audio::presets::SignalParameters;
use crate::audio::processing::mixer::{AudioSource, Mixer, TrackCommand, TrackHandle};
use crate::logging::LogThrottle;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast::Receiver;
use tokio::sync::{RwLock, broadcast};

const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const WARN_INTERVAL: Duration = Duration::from_secs(5);
const CHANNEL_CAPACITY: usize = 16; // Buffer up to 16 chunks (320ms at 20ms per chunk)

struct OutgoingChain {
    chain: RadioEffectChain,
    gain: f32,
}

pub type ProcessorRef = Arc<RwLock<AudioProcessor>>;

pub struct AudioProcessor {
    mixer: Mixer,
    dsp_chain: RadioEffectChain,
    outgoing: Vec<OutgoingChain>,
    live_gain: f32,
    fade_frames_left: u32,
    current_preset: SignalParameters,
    samples_processed: u64, // Total stereo frames processed (not individual samples)
    opus_encoder: OpusEncoder,
    opus_stream: broadcast::Sender<Vec<u8>>,
    encode_warnings: LogThrottle,
    slow_warnings: LogThrottle,
}

impl AudioProcessor {
    pub fn new(initial_preset: SignalParameters) -> Self {
        let mixer = Mixer::new();
        let dsp_chain = RadioEffectChain::new(&initial_preset);
        let opus_encoder = OpusEncoder::default();

        Self {
            mixer,
            dsp_chain,
            outgoing: Vec::new(),
            live_gain: 1.0,
            fade_frames_left: 0,
            current_preset: initial_preset,
            samples_processed: 0,
            opus_encoder,
            opus_stream: broadcast::channel(CHANNEL_CAPACITY).0,
            encode_warnings: LogThrottle::new(WARN_INTERVAL),
            slow_warnings: LogThrottle::new(WARN_INTERVAL),
        }
    }

    pub fn add_track(
        &mut self,
        source: Box<dyn AudioSource>,
        volume: f32,
        commands: Vec<TrackCommand>,
    ) -> TrackHandle {
        self.mixer.add_track(source, volume, commands)
    }

    pub fn stream_opus(&self) -> Receiver<Vec<u8>> {
        self.opus_stream.subscribe()
    }

    pub fn listener_count(&self) -> usize {
        self.opus_stream.receiver_count()
    }

    pub fn start_preset_transition(&mut self, to_preset: SignalParameters, duration_ms: f32) {
        let fade_frames = (duration_ms / 1000.0 * SAMPLE_RATE as f32).round() as u32;
        if fade_frames == 0 {
            self.set_preset_immediate(to_preset);
            return;
        }

        self.outgoing.push(OutgoingChain {
            chain: self.dsp_chain.clone(),
            gain: self.live_gain,
        });
        self.dsp_chain.update_preset(&to_preset);
        self.current_preset = to_preset;
        self.live_gain = 0.0;
        self.fade_frames_left = fade_frames;
    }

    pub fn set_preset_immediate(&mut self, preset: SignalParameters) {
        self.dsp_chain.update_preset(&preset);
        self.current_preset = preset;
        self.outgoing.clear();
        self.live_gain = 1.0;
        self.fade_frames_left = 0;
    }

    pub fn current_preset_name(&self) -> &str {
        &self.current_preset.name
    }

    pub fn is_transitioning(&self) -> bool {
        !self.outgoing.is_empty()
    }

    fn mix_frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let live = self.dsp_chain.process_frame(input);
        if self.outgoing.is_empty() {
            return live;
        }

        let step = 1.0 / self.fade_frames_left as f32;
        self.live_gain += (1.0 - self.live_gain) * step;
        let mut mixed = [live[0] * self.live_gain, live[1] * self.live_gain];
        for outgoing in &mut self.outgoing {
            outgoing.gain -= outgoing.gain * step;
            let frame = outgoing.chain.process_frame(input);
            mixed[0] += frame[0] * outgoing.gain;
            mixed[1] += frame[1] * outgoing.gain;
        }

        self.fade_frames_left -= 1;
        if self.fade_frames_left == 0 {
            self.outgoing.clear();
            self.live_gain = 1.0;
        }
        mixed
    }

    pub fn process_next_chunk(&mut self) -> Vec<[f32; 2]> {
        let start = Instant::now();

        let mut buffer = vec![[0.0, 0.0]; FRAME_SIZE];

        self.mixer.drain_commands();

        for frame in buffer.iter_mut() {
            let mixed = self.mixer.mix_next_frame();
            *frame = self.mix_frame(mixed);
        }

        // Track total frames processed (stereo frames, not individual samples)
        self.samples_processed += FRAME_SIZE as u64;

        // Encode to Opus and broadcast to web clients
        if self.opus_stream.receiver_count() > 0
            && let Err(e) = self
                .opus_encoder
                .encode(&buffer)
                .map(|packet| self.opus_stream.send(packet))
            && let Some(suppressed) = self.encode_warnings.allow()
        {
            tracing::error!(suppressed, "Opus encoding error: {e:#}");
        }

        // Check if generation is keeping up with real-time
        let elapsed = start.elapsed();
        let audio_duration_ms = (FRAME_SIZE as f64 / SAMPLE_RATE as f64) * 1000.0;
        let generation_time_ms = elapsed.as_secs_f64() * 1000.0;

        // Warn if we're taking longer than the audio duration (not keeping up with real-time)
        if generation_time_ms > audio_duration_ms
            && let Some(suppressed) = self.slow_warnings.allow()
        {
            tracing::warn!(
                suppressed,
                "Audio generation too slow: took {:.2}ms to generate {:.2}ms of audio ({}% real-time)",
                generation_time_ms,
                audio_duration_ms,
                (audio_duration_ms / generation_time_ms * 100.0) as u32
            );
        }

        buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset() -> SignalParameters {
        serde_json::from_str(include_str!("../default_presets/clear_signal.json")).unwrap()
    }

    fn gain_total(processor: &AudioProcessor) -> f32 {
        processor.live_gain + processor.outgoing.iter().map(|o| o.gain).sum::<f32>()
    }

    #[test]
    fn overlapping_fades_keep_gains_summing_to_one_and_drop_finished_chains() {
        let mut processor = AudioProcessor::new(preset());
        let fade_frames = (SAMPLE_RATE / 10) as usize;

        processor.start_preset_transition(preset(), 100.0);
        for _ in 0..fade_frames / 2 {
            processor.mix_frame([0.0, 0.0]);
            assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
        }
        processor.start_preset_transition(preset(), 100.0);
        assert_eq!(processor.outgoing.len(), 2);
        assert!((gain_total(&processor) - 1.0).abs() < 1e-4);

        for _ in 0..fade_frames - 1 {
            processor.mix_frame([0.0, 0.0]);
            assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
        }
        assert!(processor.is_transitioning());
        processor.mix_frame([0.0, 0.0]);
        assert!(!processor.is_transitioning());
        assert_eq!(processor.live_gain, 1.0);
    }
}
