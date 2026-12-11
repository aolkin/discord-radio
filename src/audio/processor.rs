use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opus_encoder::OpusOutput;
use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::chain::SignalProcessorStage;
use crate::audio::dsp::sources::SignalSourceStage;
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::presets::{SignalEdit, SignalParameters};
use crate::audio::ramp::Ramp;
use crate::audio::sources::AudioSource;
use crate::audio::sources::track::{Track, TrackCommand, TrackHandle};
use crate::logging::LogThrottle;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, mpsc};

pub const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const LIVE_EDIT_FADE_MS: f32 = 50.0;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct LiveEditor {
    edits: mpsc::UnboundedSender<Vec<SignalEdit>>,
}

impl LiveEditor {
    pub fn send(
        &self,
        preset: &SignalParameters,
        mut edits: Vec<SignalEdit>,
    ) -> anyhow::Result<SignalParameters> {
        let edited = preset.updated(&edits)?;
        if edits.is_empty() {
            return Ok(edited);
        }
        for edit in &mut edits {
            edit.prepare();
        }
        self.edits
            .send(edits)
            .map_err(|_| anyhow::anyhow!("the audio processor stopped"))?;
        Ok(edited)
    }
}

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
    edits: mpsc::UnboundedReceiver<Vec<SignalEdit>>,
    edit_sender: mpsc::UnboundedSender<Vec<SignalEdit>>,
    clock: FrameCounter,
    current_preset: SignalParameters,
    edited: bool,
    samples_processed: u64, // Total stereo frames processed (not individual samples)
    pub output: OpusOutput,
    slow_warnings: LogThrottle,
}

impl AudioProcessor {
    pub fn new(initial_preset: SignalParameters) -> Self {
        let dsp_chain = (&initial_preset).into();
        let clock = FrameCounter::new();
        let (edit_sender, edits) = mpsc::unbounded_channel();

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
            edits,
            edit_sender,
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

    fn crossfade(
        &mut self,
        chain: Vec<SignalProcessorStage>,
        sources: Vec<SignalSourceStage>,
        duration_ms: f32,
    ) {
        let fade_frames = ((duration_ms / 1000.0 * SAMPLE_RATE as f32).round() as u64).max(1);
        let start = self.clock.get();
        for outgoing in &mut self.outgoing {
            outgoing.ramp = Ramp {
                from: outgoing.ramp.current_value(),
                to: 0.0,
                start,
                end: start + fade_frames,
                clock: self.clock.clone(),
            };
        }
        let previous = std::mem::replace(&mut self.dsp_chain, chain);
        let previous_sources = std::mem::replace(&mut self.sources, sources);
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
        self.live_ramp = Ramp {
            from: 0.0,
            to: 1.0,
            start,
            end: start + fade_frames,
            clock: self.clock.clone(),
        };
    }

    pub fn start_preset_transition(&mut self, to_preset: SignalParameters, duration_ms: f32) {
        self.crossfade((&to_preset).into(), (&to_preset).into(), duration_ms);
        self.current_preset = to_preset;
        self.edited = false;
    }

    pub fn current_preset(&self) -> &SignalParameters {
        &self.current_preset
    }

    pub fn is_edited(&self) -> bool {
        self.edited
    }

    pub fn live_editor(&self) -> LiveEditor {
        LiveEditor {
            edits: self.edit_sender.clone(),
        }
    }

    fn apply_edits(&mut self, edits: Vec<SignalEdit>) {
        let preset = match self.current_preset.updated(&edits) {
            Ok(preset) => preset,
            Err(e) => {
                tracing::warn!("Dropping live edits that no longer apply: {e:#}");
                return;
            }
        };
        let mut restructured = None;
        for edit in edits {
            match edit {
                SignalEdit::Effects(edit) => {
                    if edit.changes_structure() && restructured.is_none() {
                        restructured = Some(self.dsp_chain.clone());
                    }
                    edit.apply_to(restructured.as_mut().unwrap_or(&mut self.dsp_chain));
                }
            }
        }
        if let Some(chain) = restructured {
            self.crossfade(chain, self.sources.clone(), LIVE_EDIT_FADE_MS);
        }
        self.current_preset = preset;
        self.edited = true;
    }

    pub fn is_transitioning(&self) -> bool {
        !self.outgoing.is_empty()
    }

    fn mix_frame(&mut self, input: Frame) -> Frame {
        let live = self.dsp_chain.process_frame(input);
        if self.outgoing.is_empty() {
            return live;
        }

        self.clock.advance();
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

    pub fn process_next_chunk(&mut self) -> [Frame; FRAME_SIZE] {
        let start = Instant::now();

        let mut buffer = [Frame::default(); FRAME_SIZE];

        while let Ok(edits) = self.edits.try_recv() {
            self.apply_edits(edits);
        }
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
