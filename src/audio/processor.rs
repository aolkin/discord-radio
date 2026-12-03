use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opus_encoder::OpusOutput;
use crate::audio::dsp::chain::SignalProcessorStage;
use crate::audio::dsp::sources::SignalSourceStage;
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
use tokio::sync::RwLock;

const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const LIVE_EDIT_FADE_MS: f32 = 50.0;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

struct OutgoingChain {
    chain: Vec<SignalProcessorStage>,
    sources: Vec<SignalSourceStage>,
    ramp: Ramp,
}

pub type ProcessorRef = Arc<RwLock<AudioProcessor>>;

pub struct AudioProcessor {
    tracks: Vec<Track>,
    dsp_chain: Vec<SignalProcessorStage>,
    sources: Vec<SignalSourceStage>,
    outgoing: Vec<OutgoingChain>,
    live_ramp: Ramp,
    clock: Arc<AtomicU64>,
    current_preset: SignalParameters,
    edited: bool,
    samples_processed: u64, // Total stereo frames processed (not individual samples)
    pub output: OpusOutput,
    slow_warnings: LogThrottle,
}

impl AudioProcessor {
    pub fn new(initial_preset: SignalParameters) -> Self {
        let dsp_chain = (&initial_preset).into();
        let clock = Arc::new(AtomicU64::new(0));

        Self {
            tracks: Vec::new(),
            dsp_chain,
            sources: (&initial_preset).into(),
            outgoing: Vec::new(),
            live_ramp: Ramp {
                from: 1.0,
                to: 1.0,
                start: 0,
                end: 0,
                clock: clock.clone(),
            },
            clock,
            current_preset: initial_preset,
            edited: false,
            samples_processed: 0,
            output: OpusOutput::new(),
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

    pub fn start_preset_transition(&mut self, to_preset: SignalParameters, duration_ms: f32) {
        let fade_frames = ((duration_ms / 1000.0 * SAMPLE_RATE as f32).round() as u64).max(1);
        let start = self.clock.load(Ordering::Relaxed);
        for outgoing in &mut self.outgoing {
            outgoing.ramp = Ramp {
                from: outgoing.ramp.current_value(),
                to: 0.0,
                start,
                end: start + fade_frames,
                clock: self.clock.clone(),
            };
        }
        let previous = std::mem::replace(&mut self.dsp_chain, (&to_preset).into());
        let previous_sources = std::mem::replace(&mut self.sources, (&to_preset).into());
        self.outgoing.push(OutgoingChain {
            chain: previous,
            sources: previous_sources,
            ramp: Ramp {
                from: self.live_ramp.current_value(),
                to: 0.0,
                start,
                end: start + fade_frames,
                clock: self.clock.clone(),
            },
        });
        self.current_preset = to_preset;
        self.edited = false;
        self.live_ramp = Ramp {
            from: 0.0,
            to: 1.0,
            start,
            end: start + fade_frames,
            clock: self.clock.clone(),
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

        self.clock.fetch_add(1, Ordering::Relaxed);
        let mut mixed = live * self.live_ramp.current_value();
        for outgoing in &mut self.outgoing {
            mixed += outgoing.chain.process_frame(input) * outgoing.ramp.current_value();
        }
        self.outgoing.retain(|outgoing| !outgoing.ramp.is_done());
        mixed
    }

    fn mix_sources(&mut self) -> Frame {
        let mut mixed = self.sources.process_frame(()) * self.live_ramp.current_value();
        for outgoing in &mut self.outgoing {
            mixed += outgoing.sources.process_frame(()) * outgoing.ramp.current_value();
        }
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
            let mixed = self.mix_tracks() + self.mix_sources();
            *frame = self
                .mix_frame(mixed)
                .map_samples(|sample| sample.clamp(-1.0, 1.0));
        }

        // Track total frames processed (stereo frames, not individual samples)
        self.samples_processed += FRAME_SIZE as u64;

        // Encode to Opus and broadcast to web clients
        self.output.send(&buffer);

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
