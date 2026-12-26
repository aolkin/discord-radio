use super::*;
use crate::audio::frames_to_duration;
use crate::audio::sources::Seekable;
use tokio::sync::oneshot;

struct Constant;

impl Iterator for Constant {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        Some(Frame::mono(1.0))
    }
}

impl Seekable for Constant {
    fn seek(&mut self, _: Duration) -> anyhow::Result<()> {
        Ok(())
    }
    fn reset(&mut self) {}
}

impl AudioSource for Constant {
    fn take_read_time(&mut self) -> Duration {
        Duration::ZERO
    }
}

fn playing_track() -> (Vec<Track>, TrackHandle, oneshot::Receiver<StopReason>) {
    let (callback, ended) = TrackCallback::oneshot();
    let (track, handle) = Track::new(
        Box::new(Constant),
        1.0,
        vec![TrackCommand::AddStopTrigger(callback)],
    );
    (vec![track], handle, ended)
}

fn pull(tracks: &mut Vec<Track>, frames: usize) -> Vec<f32> {
    for track in tracks.iter_mut() {
        track.apply_commands();
    }
    (0..frames)
        .map(|_| {
            let mut mixed = Frame::default();
            tracks.retain_mut(|track| track.next().inspect(|frame| mixed += *frame).is_some());
            mixed[0]
        })
        .collect()
}

#[test]
fn volume_ramp_started_late_ends_after_its_own_length() {
    let (mut tracks, handle, _) = playing_track();
    pull(&mut tracks, 1000);
    handle
        .send(TrackCommand::SetVolume {
            volume: 0.0,
            fade: frames_to_duration(1000),
            at: None,
        })
        .unwrap();
    let ramp = pull(&mut tracks, 1000);
    assert!(ramp[500] > 0.0 && ramp[500] < 1.0);
    assert_eq!(pull(&mut tracks, 1), [0.0]);
}

#[test]
fn stop_fades_then_removes_the_track() {
    let (mut tracks, handle, mut ended) = playing_track();
    handle
        .send(TrackCommand::Stop {
            fade: frames_to_duration(100),
            at: Some(frames_to_duration(200)),
        })
        .unwrap();
    let out = pull(&mut tracks, 300);
    assert_eq!(out[150], 1.0);
    assert!(out[250] > 0.0 && out[250] < 1.0);
    assert!(ended.try_recv().is_err());
    assert_eq!(pull(&mut tracks, 1), [0.0]);
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));

    let (mut tracks, handle, mut ended) = playing_track();
    pull(&mut tracks, 500);
    handle
        .send(TrackCommand::Stop {
            fade: frames_to_duration(100),
            at: Some(frames_to_duration(100)),
        })
        .unwrap();
    let out = pull(&mut tracks, 100);
    assert!(out[50] > 0.0 && out[50] < 1.0);
    assert!(ended.try_recv().is_err());
    pull(&mut tracks, 1);
    assert!(ended.try_recv().is_ok());

    let (mut tracks, handle, mut ended) = playing_track();
    pull(&mut tracks, 10);
    handle
        .send(TrackCommand::Stop {
            fade: Duration::ZERO,
            at: None,
        })
        .unwrap();
    assert_eq!(pull(&mut tracks, 1), [0.0]);
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));
    assert!(!handle.send(TrackCommand::SetLoops(true)).unwrap());
}

#[test]
fn trigger_fires_at_its_frame_even_when_a_stop_lands_there() {
    let (mut tracks, handle, _) = playing_track();
    let (callback, mut fired) = TrackCallback::oneshot();
    handle
        .send(TrackCommand::AddTrigger {
            at: frames_to_duration(100),
            callback,
        })
        .unwrap();
    pull(&mut tracks, 100);
    assert!(fired.try_recv().is_err());
    pull(&mut tracks, 1);
    assert!(fired.try_recv().is_ok());

    let (mut tracks, handle, mut ended) = playing_track();
    let (callback, mut fired) = TrackCallback::oneshot();
    handle
        .send(TrackCommand::AddTrigger {
            at: frames_to_duration(100),
            callback,
        })
        .unwrap();
    handle
        .send(TrackCommand::Stop {
            fade: Duration::ZERO,
            at: Some(frames_to_duration(100)),
        })
        .unwrap();
    pull(&mut tracks, 101);
    assert!(fired.try_recv().is_ok());
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));
}
