use crate::audio::analysis::AnalysisOutput;
use crate::audio::analysis::waveform::WaveformOutput;
use crate::audio::codec::opus_encoder::OpusOutput;
use crate::audio::codec::timed_file::thread_read_time;
use crate::audio::dsp::FrameProcessor;
use crate::audio::dsp::chain::{ChainEdit, SignalChain};
use crate::audio::dsp::sources::SignalSources;
use crate::audio::dsp::sources::SourceEdit;
use crate::audio::frame::Frame;
use crate::audio::presets::SignalParameters;
use crate::audio::ramp::Ramp;
use crate::audio::sources::AudioSource;
use crate::audio::sources::track::{Track, TrackCommand, TrackHandle};
use crate::audio::{duration_to_frames, frames_to_duration};
use crate::logging::LogThrottle;
use anyhow::Context;
use rustix::time::{ClockId, clock_gettime};
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

pub const FRAME_SIZE: usize = 960; // 20ms at 48kHz

const WARN_INTERVAL: Duration = Duration::from_secs(1);

struct OutgoingChain {
    chain: SignalChain,
    sources: SignalSources,
    ramp: Ramp,
}

/// CPU time used by the current thread.
fn thread_cpu_time() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).unwrap_or_default()
}

/// Time the current thread has been ready to run but waiting for a CPU. `None` where the OS
/// doesn't report it.
fn thread_cpu_wait() -> Option<Duration> {
    let stats = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let wait_nanos = stats.split_whitespace().nth(1)?.parse().ok()?;
    Some(Duration::from_nanos(wait_nanos))
}

pub type ProcessorRef = Arc<RwLock<AudioProcessor>>;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SignalEdit {
    Chain(ChainEdit),
    Source(SourceEdit),
}

pub struct AudioProcessor {
    tracks: Vec<Track>,
    dsp_chain: SignalChain,
    sources: SignalSources,
    outgoing: Vec<OutgoingChain>,
    live_ramp: Ramp,
    clock: u64,
    edited: bool,
    samples_processed: u64, // Total stereo frames processed (not individual samples)
    pub output: OpusOutput,
    pub analysis: AnalysisOutput,
    pub waveform: WaveformOutput,
    slow_warnings: LogThrottle,
}

impl AudioProcessor {
    pub fn new() -> Self {
        let initial_preset = SignalParameters::default();
        let dsp_chain = (&initial_preset).into();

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
            },
            clock: 0,
            edited: false,
            samples_processed: 0,
            output: OpusOutput::new(),
            analysis: AnalysisOutput::new(),
            waveform: WaveformOutput::new(),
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

    pub fn start_preset_transition(&mut self, to_preset: SignalParameters, duration: Duration) {
        let fade_frames = duration_to_frames(duration).max(1);
        let start = self.clock;
        for outgoing in &mut self.outgoing {
            outgoing.ramp = Ramp {
                from: outgoing.ramp.current_value(self.clock),
                to: 0.0,
                start,
                end: start + fade_frames,
            };
        }
        let previous = std::mem::replace(&mut self.dsp_chain, (&to_preset).into());
        let previous_sources = std::mem::replace(&mut self.sources, (&to_preset).into());
        self.outgoing.push(OutgoingChain {
            chain: previous,
            sources: previous_sources,
            ramp: Ramp {
                from: self.live_ramp.current_value(self.clock),
                to: 0.0,
                start,
                end: start + fade_frames,
            },
        });
        self.live_ramp = Ramp {
            from: 0.0,
            to: 1.0,
            start,
            end: start + fade_frames,
        };
        self.edited = false;
    }

    pub fn edit_signal(&mut self, edits: Vec<SignalEdit>) -> anyhow::Result<()> {
        if edits.is_empty() {
            return Ok(());
        }
        let mut chain = self.dsp_chain.clone();
        let mut sources = self.sources.clone();
        for (position, edit) in edits.into_iter().enumerate() {
            match edit {
                SignalEdit::Chain(edit) => chain.apply(edit),
                SignalEdit::Source(edit) => sources.apply(edit),
            }
            .with_context(|| format!("edit {position}"))?;
        }
        self.dsp_chain = chain;
        self.sources = sources;
        self.edited = true;
        Ok(())
    }

    pub fn is_edited(&self) -> bool {
        self.edited
    }

    pub fn chain(&self) -> &SignalChain {
        &self.dsp_chain
    }

    pub fn sources(&self) -> &SignalSources {
        &self.sources
    }

    pub fn is_transitioning(&self) -> bool {
        !self.outgoing.is_empty()
    }

    fn mix_frame(&mut self, input: Frame) -> Frame {
        let live = self.dsp_chain.process_frame(input);
        if self.outgoing.is_empty() {
            return live;
        }

        self.clock += 1;
        let mut mixed = live * self.live_ramp.current_value(self.clock);
        for outgoing in &mut self.outgoing {
            mixed += outgoing.chain.process_frame(input) * outgoing.ramp.current_value(self.clock);
        }
        self.outgoing
            .retain(|outgoing| !outgoing.ramp.is_done(self.clock));
        mixed
    }

    fn mix_sources(&mut self) -> Frame {
        let mut mixed = self.sources.process_frame(()) * self.live_ramp.current_value(self.clock);
        for outgoing in &mut self.outgoing {
            mixed += outgoing.sources.process_frame(()) * outgoing.ramp.current_value(self.clock);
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
        // Read before the thread CPU clock, because the kernel can switch threads during that call.
        let wait_start = thread_cpu_wait();
        let start = Instant::now();
        let cpu_start = thread_cpu_time();
        let read_start = thread_read_time();

        let mut buffer = [Frame::default(); FRAME_SIZE];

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
        let opus_start = Instant::now();
        self.output.send(&buffer);
        let analysis_start = Instant::now();
        self.analysis.send(&buffer);
        self.waveform.send(&buffer);
        let analysis_time = analysis_start.elapsed();
        let opus_time = analysis_start - opus_start;

        // Check if generation is keeping up with real-time
        let elapsed = start.elapsed();
        let audio_duration = frames_to_duration(FRAME_SIZE as u64);

        // Warn if we're taking longer than the audio duration (not keeping up with real-time)
        if elapsed > audio_duration
            && let Some(suppressed) = self.slow_warnings.allow()
        {
            let cpu_wait = thread_cpu_wait()
                .zip(wait_start)
                .map_or("unknown".into(), |(now, start)| {
                    format!("{:.2?}", now - start)
                });
            tracing::warn!(
                suppressed,
                "Audio generation too slow: took {:.2?} to generate {:.2?} of audio ({}% real-time); CPU: {:.2?}, waiting for CPU: {}, file reads: {:.2?}, Opus: {:.2?}, analysis: {:.2?}",
                elapsed,
                audio_duration,
                (audio_duration.as_secs_f64() / elapsed.as_secs_f64() * 100.0) as u32,
                thread_cpu_time().saturating_sub(cpu_start),
                cpu_wait,
                thread_read_time() - read_start,
                opus_time,
                analysis_time,
            );
        }

        buffer
    }
}

#[cfg(test)]
mod tests;
