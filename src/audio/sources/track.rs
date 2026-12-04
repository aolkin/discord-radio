use crate::audio::SAMPLE_RATE;
use crate::audio::frame::Frame;
use crate::audio::sources::AudioSource;
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

use crate::audio::helpers::perceptual_level_to_amplitude;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// A source played to its end.
    Completed,
    /// Stopped at a requested time.
    Stopped,
    /// A looping source failed to restart.
    FailedReset,
    /// Dropped before any other reason was set.
    Dropped,
    /// The end signal was lost.
    Lost,
}

const COMMAND_QUEUE_SIZE: usize = 10;

pub struct TrackCallback<T>(Box<dyn FnOnce(T) + Send + Sync>);

impl<T> TrackCallback<T> {
    pub fn new(future: impl FnOnce(T) + Send + Sync + 'static) -> Self {
        TrackCallback(Box::new(future))
    }

    pub fn oneshot() -> (TrackCallback<T>, oneshot::Receiver<T>)
    where
        T: Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let callback = Self::new(move |t| {
            let _ = tx.send(t);
        });
        (callback, rx)
    }

    fn trigger(self, arg: T) {
        self.0(arg);
    }
}

/// An edit to a track, sent with [`TrackHandle::send`]. The processor applies
/// edits at the start of its next chunk, in the order they were sent.
pub enum TrackCommand {
    /// * `volume` - User-facing volume (0.0-2.0). This is converted to amplitude using
    ///   perceptual (logarithmic) scaling. 0.0 = silence, 1.0 = unity gain, 2.0 = +18dB boost.
    /// * `fade` - Time to ramp linearly from the current volume. Zero applies it at once.
    /// * `at` - When the ramp starts (see [`Self::Stop`]).
    ///
    /// Replaces any volume ramp in progress on the track.
    SetVolume {
        volume: f32,
        fade: Duration,
        at: Option<Duration>,
    },
    SetLoops(bool),
    /// Sets the track's stop, replacing any earlier one. Once the track has
    /// played for `at` (frames the processor has output for it, across loops;
    /// `None` means now), it ramps linearly to silence over `fade`, then
    /// stops, overwriting any in-progress volume ramp at the time.
    Stop {
        fade: Duration,
        at: Option<Duration>,
    },
    /// Runs `callback` once the track has played for `at` (see [`Self::Stop`]).
    /// It runs inside the processor's render path while the processor lock is
    /// held, so it must not block. It is dropped without running if the track
    /// ends first.
    AddTrigger {
        at: Duration,
        callback: TrackCallback<()>,
    },
    /// Runs the callback with the reason the track ends. It runs inside the
    /// processor's render path while the processor lock is held, so it must not
    /// block. It is dropped without running if the track is lost without a
    /// reason.
    AddStopTrigger(TrackCallback<StopReason>),
}

/// Sends edits to a track.
#[derive(Clone, Debug)]
pub struct TrackHandle {
    commands: mpsc::Sender<TrackCommand>,
}

impl PartialEq for TrackHandle {
    fn eq(&self, other: &Self) -> bool {
        self.commands.same_channel(&other.commands)
    }
}

impl TrackHandle {
    /// Returns `Ok(false)` if the track has ended, and an error if its
    /// command queue is full.
    pub fn send(&self, command: TrackCommand) -> anyhow::Result<bool> {
        match self.commands.try_send(command) {
            Ok(()) => Ok(true),
            Err(mpsc::error::TrySendError::Closed(_)) => Ok(false),
            Err(mpsc::error::TrySendError::Full(_)) => {
                anyhow::bail!("Track command queue is full")
            }
        }
    }
}

enum Keyframe {
    StartFade { target: f32, frames: u64 },
    Trigger(TrackCallback<()>),
}

struct Stop {
    start: u64,
    end: u64,
}

/// Moves a track's user volume linearly from `from` to `target` over
/// `frames`, starting at played frame `start`.
struct VolumeRamp {
    from: f32,
    to: f32,
    start: u64,
    end: u64,
}

impl Stop {
    fn matches_ramp(&self, ramp: &Option<VolumeRamp>) -> bool {
        ramp.as_ref()
            .is_some_and(|ramp| ramp.to == 0.0 && ramp.end == self.end)
    }
}

struct Schedule {
    /// User-facing volume (0.0-2.0).
    volume: f32,
    amplitude: f32,
    /// Keyed by the played frame at which the keyframe applies, then by the
    /// order the keyframes were added.
    keyframes: BTreeMap<(u64, u64), Keyframe>,
    next_keyframe_id: u64,
    stop: Option<Stop>,
    ramp: Option<VolumeRamp>,
}

impl Schedule {
    fn new(volume: f32) -> Self {
        Self {
            volume,
            amplitude: perceptual_level_to_amplitude(volume),
            keyframes: BTreeMap::new(),
            next_keyframe_id: 0,
            stop: None,
            ramp: None,
        }
    }

    fn add_keyframe(&mut self, frame: u64, keyframe: Keyframe) {
        self.keyframes
            .insert((frame, self.next_keyframe_id), keyframe);
        self.next_keyframe_id += 1;
    }

    fn set_stop(&mut self, start: u64, fade: u64) {
        let new_stop = Stop {
            start,
            end: start + fade,
        };
        if self
            .stop
            .replace(new_stop)
            .is_some_and(|old| old.matches_ramp(&self.ramp))
        {
            self.ramp = None;
        }
    }

    fn active_stop(&self, played_frames: u64) -> Option<&Stop> {
        self.stop
            .as_ref()
            .filter(|stop| played_frames >= stop.start)
    }

    fn stop_reached(&self, played_frames: u64) -> bool {
        self.active_stop(played_frames)
            .is_some_and(|stop| played_frames >= stop.end)
    }

    /// Skips `StartFade` keyframes while the stop's fade runs.
    fn apply_due_keyframes(&mut self, played_frames: u64) {
        while let Some(entry) = self.keyframes.first_entry()
            && entry.key().0 <= played_frames
        {
            match entry.remove() {
                Keyframe::StartFade { target, frames } => {
                    if self.active_stop(played_frames).is_none() {
                        self.ramp = Some(VolumeRamp {
                            from: self.volume,
                            to: target,
                            start: played_frames,
                            end: played_frames + frames,
                        });
                    }
                }
                Keyframe::Trigger(callback) => {
                    callback.trigger(());
                }
            }
        }
        if let Some(stop) = self.active_stop(played_frames)
            && !stop.matches_ramp(&self.ramp)
        {
            self.ramp = Some(VolumeRamp {
                from: self.volume,
                to: 0.0,
                start: stop.start,
                end: stop.end,
            });
        }
    }

    fn update_amplitude(&mut self, played_frames: u64) {
        if let Some(ramp) = &self.ramp {
            if played_frames >= ramp.end {
                self.volume = ramp.to;
                self.ramp = None;
            } else {
                let elapsed = played_frames.saturating_sub(ramp.start);
                let progress = elapsed as f32 / (ramp.end - ramp.start) as f32;
                self.volume = ramp.from + (ramp.to - ramp.from) * progress;
            }
            self.amplitude = perceptual_level_to_amplitude(self.volume);
        }
    }
}

pub struct Track {
    source: Box<dyn AudioSource>,
    loops: bool,
    played_frames: u64,
    schedule: Schedule,
    commands: mpsc::Receiver<TrackCommand>,
    stop_triggers: Vec<TrackCallback<StopReason>>,
}

impl Track {
    /// Applies `commands` in order before the track plays.
    pub fn new(
        source: Box<dyn AudioSource>,
        volume: f32,
        commands: Vec<TrackCommand>,
    ) -> (Self, TrackHandle) {
        let (commands_tx, commands_rx) = mpsc::channel(COMMAND_QUEUE_SIZE);
        let mut track = Self {
            source,
            loops: false,
            played_frames: 0,
            schedule: Schedule::new(volume),
            commands: commands_rx,
            stop_triggers: Vec::new(),
        };
        for command in commands {
            track.apply(command);
        }
        (
            track,
            TrackHandle {
                commands: commands_tx,
            },
        )
    }

    /// Applies the edits sent through the track's [`TrackHandle`].
    pub fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            self.apply(command);
        }
    }

    fn apply(&mut self, command: TrackCommand) {
        let frames =
            |duration: Duration| (duration.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u64;
        match command {
            TrackCommand::SetVolume { volume, fade, at } => self.schedule.add_keyframe(
                self.start_frame(at.map(frames)),
                Keyframe::StartFade {
                    target: volume,
                    frames: frames(fade),
                },
            ),
            TrackCommand::SetLoops(loops) => self.loops = loops,
            TrackCommand::Stop { fade, at } => {
                let start = self.start_frame(at.map(frames));
                self.schedule.set_stop(start, frames(fade));
            }
            TrackCommand::AddTrigger { at, callback } => self
                .schedule
                .add_keyframe(frames(at), Keyframe::Trigger(callback)),
            TrackCommand::AddStopTrigger(callback) => self.stop_triggers.push(callback),
        }
    }

    fn start_frame(&self, at: Option<u64>) -> u64 {
        let played_frames = self.played_frames;
        at.map_or(played_frames, |at| at.max(played_frames))
    }

    /// Only the first call has an effect.
    fn end(&mut self, reason: StopReason) {
        for callback in self.stop_triggers.drain(..) {
            callback.trigger(reason);
        }
    }
}

impl Iterator for Track {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        self.schedule.apply_due_keyframes(self.played_frames);
        if self.schedule.stop_reached(self.played_frames) {
            self.end(StopReason::Stopped);
            return None;
        }
        self.schedule.update_amplitude(self.played_frames);

        const MAX_RESET_ATTEMPTS: u32 = 3;
        let mut reset_attempts = 0;

        loop {
            match self.source.next() {
                Some(frame) => {
                    self.played_frames += 1;
                    return Some(frame * self.schedule.amplitude);
                }
                None if self.loops && reset_attempts < MAX_RESET_ATTEMPTS => {
                    self.source.reset();
                    reset_attempts += 1;
                }
                None => {
                    let reason = if reset_attempts >= MAX_RESET_ATTEMPTS {
                        tracing::error!(
                            "Track failed to reset after {} attempts, stopping playback",
                            MAX_RESET_ATTEMPTS
                        );
                        StopReason::FailedReset
                    } else {
                        StopReason::Completed
                    };
                    self.end(reason);
                    return None;
                }
            }
        }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        self.end(StopReason::Dropped);
    }
}

#[cfg(test)]
mod tests;
