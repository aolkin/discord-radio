use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opus_encoder::OpusEncoder;
use crate::audio::dsp::chain::SignalProcessorStage;
use crate::audio::dsp::scaled::{Scalable, Scaled};
use crate::audio::dsp::sources::{Frame, FrameGenerator, FrameSource, SignalSource};
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::presets::{EffectEdit, PresetChange, SignalParameters};
use crate::audio::processing::mixer::{AudioSource, Mixer, TrackCommand, TrackHandle};
use crate::logging::LogThrottle;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast::Receiver;
use tokio::sync::{RwLock, broadcast};

const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const LIVE_EDIT_FADE_MS: f32 = 50.0;
const WARN_INTERVAL: Duration = Duration::from_secs(5);
const CHANNEL_CAPACITY: usize = 16; // Buffer up to 16 chunks (320ms at 20ms per chunk)

struct OutgoingChain {
    processors: Vec<SignalProcessorStage>,
    sources: Vec<SignalSource>,
    start_gain: f32,
}

impl OutgoingChain {
    fn gain(&self, progress: f32) -> f32 {
        self.start_gain * (1.0 - progress)
    }

    pub fn processors_at(&mut self, progress: f32) -> Scaled<'_, Vec<SignalProcessorStage>> {
        let gain = self.gain(progress);
        self.processors.scale(gain)
    }

    pub fn sources_at(&mut self, progress: f32) -> Scaled<'_, Vec<SignalSource>> {
        let gain = self.gain(progress);
        self.sources.scale(gain)
    }
}

pub type ProcessorRef = Arc<RwLock<AudioProcessor>>;

pub struct AudioProcessor {
    mixer: Mixer,
    dsp_chain: Vec<SignalProcessorStage>,
    sources: Vec<SignalSource>,
    outgoing: Vec<OutgoingChain>,
    live_start_gain: f32,
    fade_total_frames: u32,
    fade_elapsed_frames: u32,
    current_preset: SignalParameters,
    edited: bool,
    samples_processed: u64, // Total stereo frames processed (not individual samples)
    opus_encoder: OpusEncoder,
    opus_stream: broadcast::Sender<Vec<u8>>,
    encode_warnings: LogThrottle,
    slow_warnings: LogThrottle,
}

impl AudioProcessor {
    pub fn new(initial_preset: SignalParameters) -> Self {
        let mixer = Mixer::new();
        let dsp_chain = (&initial_preset).into();
        let opus_encoder = OpusEncoder::default();

        Self {
            mixer,
            dsp_chain,
            sources: (&initial_preset).into(),
            outgoing: Vec::new(),
            live_start_gain: 1.0,
            fade_total_frames: 1,
            fade_elapsed_frames: 1,
            current_preset: initial_preset,
            edited: false,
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
        let fade_frames = ((duration_ms / 1000.0 * SAMPLE_RATE as f32).round() as u32).max(1);
        let progress = self.fade_progress();
        for outgoing in &mut self.outgoing {
            outgoing.start_gain *= 1.0 - progress;
        }
        let previous = std::mem::replace(&mut self.dsp_chain, (&to_preset).into());
        let previous_sources = std::mem::replace(&mut self.sources, (&to_preset).into());
        self.outgoing.push(OutgoingChain {
            processors: previous,
            sources: previous_sources,
            start_gain: self.live_gain(),
        });
        self.current_preset = to_preset;
        self.edited = false;
        self.live_start_gain = 0.0;
        self.fade_total_frames = fade_frames;
        self.fade_elapsed_frames = 0;
    }

    fn fade_progress(&self) -> f32 {
        self.fade_elapsed_frames as f32 / self.fade_total_frames as f32
    }

    fn live_gain(&self) -> f32 {
        self.live_start_gain + (1.0 - self.live_start_gain) * self.fade_progress()
    }

    pub fn current_preset(&self) -> &SignalParameters {
        &self.current_preset
    }

    pub fn is_edited(&self) -> bool {
        self.edited
    }

    pub fn apply_edits(&mut self, edits: Vec<EffectEdit>) -> anyhow::Result<()> {
        if edits.is_empty() {
            return Ok(());
        }
        let (preset, change) = self.current_preset.updated(edits)?;
        match change {
            PresetChange::Structure => self.start_preset_transition(preset, LIVE_EDIT_FADE_MS),
            PresetChange::Params(updates) => {
                for (index, params) in updates {
                    self.dsp_chain[index].update(&params);
                }
                self.current_preset = preset;
            }
        }
        self.edited = true;
        Ok(())
    }

    pub fn is_transitioning(&self) -> bool {
        !self.outgoing.is_empty()
    }

    fn next_frame(&mut self) -> [f32; 2] {
        let progress = self.fade_progress();
        let live_gain = self.live_gain();

        let mixed = self.mixer.next().into();
        let live = self.sources.scale(live_gain).next_frame();
        let outgoing: Frame = self
            .outgoing
            .iter_mut()
            .map(|outgoing| outgoing.sources_at(progress))
            .sum();
        let input: Frame = [mixed, live, outgoing].into_iter().sum();

        let live = self.dsp_chain.process_frame(*input);
        if self.outgoing.is_empty() {
            return live;
        }
        let live: Frame = live.into();

        self.fade_elapsed_frames += 1;

        let mixed = live * live_gain;
        let outgoing: Frame = self
            .outgoing
            .iter_mut()
            .map(|outgoing| Frame::from(outgoing.processors_at(progress).process_frame(*input)))
            .sum();
        let mixed = *(mixed + outgoing);

        if self.fade_elapsed_frames == self.fade_total_frames {
            self.outgoing.clear();
            self.live_start_gain = 1.0;
        }
        mixed
    }

    pub fn process_next_chunk(&mut self) -> Vec<[f32; 2]> {
        let start = Instant::now();

        let mut buffer = vec![[0.0, 0.0]; FRAME_SIZE];

        self.mixer.drain_commands();

        for frame in buffer.iter_mut() {
            *frame = self.next_frame();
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
mod tests;
