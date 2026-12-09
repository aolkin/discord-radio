use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opus_encoder::OpusEncoder;
use crate::audio::dsp::chain::SignalProcessorStage;
use crate::audio::dsp::{Configurable, FrameProcessor};
use crate::audio::frame::Frame;
use crate::audio::presets::{EffectEdit, PresetChange, SignalParameters};
use crate::audio::ramp::Ramp;
use crate::audio::sources::AudioSource;
use crate::audio::sources::track::{Track, TrackCommand, TrackHandle};
use crate::logging::LogThrottle;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::Receiver;
use tokio::sync::{RwLock, broadcast};

const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const LIVE_EDIT_FADE_MS: f32 = 50.0;
const WARN_INTERVAL: Duration = Duration::from_secs(5);
const CHANNEL_CAPACITY: usize = 16; // Buffer up to 16 chunks (320ms at 20ms per chunk)

struct OutgoingChain {
    chain: Vec<SignalProcessorStage>,
    ramp: Ramp,
}

pub type ProcessorRef = Arc<RwLock<AudioProcessor>>;

pub struct AudioProcessor {
    tracks: Vec<Track>,
    dsp_chain: Vec<SignalProcessorStage>,
    outgoing: Vec<OutgoingChain>,
    live_ramp: Ramp,
    transition_frame: Arc<AtomicU64>,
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
        let dsp_chain = (&initial_preset).into();
        let opus_encoder = OpusEncoder::default();
        let transition_frame = Arc::new(AtomicU64::new(0));

        Self {
            tracks: Vec::new(),
            dsp_chain,
            outgoing: Vec::new(),
            live_ramp: Ramp {
                from: 1.0,
                to: 1.0,
                start: 0,
                end: 0,
                clock: transition_frame.clone(),
            },
            transition_frame,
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
        let (track, handle) = Track::new(source, volume, commands);
        self.tracks.push(track);
        handle
    }

    pub fn stream_opus(&self) -> Receiver<Vec<u8>> {
        self.opus_stream.subscribe()
    }

    pub fn listener_count(&self) -> usize {
        self.opus_stream.receiver_count()
    }

    pub fn start_preset_transition(&mut self, to_preset: SignalParameters, duration_ms: f32) {
        let fade_frames = ((duration_ms / 1000.0 * SAMPLE_RATE as f32).round() as u64).max(1);
        let start = self.transition_frame.load(Ordering::Relaxed);
        for outgoing in &mut self.outgoing {
            outgoing.ramp = Ramp {
                from: outgoing.ramp.current_value(),
                to: 0.0,
                start,
                end: start + fade_frames,
                clock: self.transition_frame.clone(),
            };
        }
        let previous = std::mem::replace(&mut self.dsp_chain, (&to_preset).into());
        self.outgoing.push(OutgoingChain {
            chain: previous,
            ramp: Ramp {
                from: self.live_ramp.current_value(),
                to: 0.0,
                start,
                end: start + fade_frames,
                clock: self.transition_frame.clone(),
            },
        });
        self.current_preset = to_preset;
        self.edited = false;
        self.live_ramp = Ramp {
            from: 0.0,
            to: 1.0,
            start,
            end: start + fade_frames,
            clock: self.transition_frame.clone(),
        };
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

    fn mix_frame(&mut self, input: Frame) -> Frame {
        let live = self.dsp_chain.process_frame(input);
        if self.outgoing.is_empty() {
            return live;
        }

        self.transition_frame.fetch_add(1, Ordering::Relaxed);
        let mut mixed = live * self.live_ramp.current_value();
        for outgoing in &mut self.outgoing {
            mixed += outgoing.chain.process_frame(input) * outgoing.ramp.current_value();
        }
        self.outgoing.retain(|outgoing| !outgoing.ramp.is_done());
        mixed
    }

    fn mix_tracks(&mut self) -> Frame {
        let mut mixed = Frame::default();
        self.tracks.retain_mut(|track| match track.next() {
            Some(frame) => {
                mixed += frame;
                true
            }
            None => false,
        });
        mixed
    }

    pub fn process_next_chunk(&mut self) -> Vec<Frame> {
        let start = Instant::now();

        let mut buffer = vec![Frame::default(); FRAME_SIZE];

        for track in &mut self.tracks {
            track.apply_commands();
        }

        for frame in buffer.iter_mut() {
            let mixed = self.mix_tracks();
            *frame = self
                .mix_frame(mixed)
                .map_samples(|sample| sample.clamp(-1.0, 1.0));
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
