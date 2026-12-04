use super::*;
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

fn frames(n: u64) -> Duration {
    Duration::from_secs_f64(n as f64 / f64::from(SAMPLE_RATE))
}

fn mixer_with_track() -> (Mixer, TrackHandle, oneshot::Receiver<StopReason>) {
    let mut mixer = Mixer::new();
    let (callback, ended) = TrackCallback::oneshot();
    let handle = mixer.add_track(
        Box::new(Constant),
        1.0,
        vec![TrackCommand::AddStopTrigger(callback)],
    );
    (mixer, handle, ended)
}

fn pull(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
    mixer.drain_commands();
    (0..frames).map(|_| mixer.mix_next_frame()[0]).collect()
}

#[test]
fn volume_ramp_started_late_ends_after_its_own_length() {
    let (mut mixer, handle, _) = mixer_with_track();
    pull(&mut mixer, 1000);
    handle
        .send(TrackCommand::SetVolume {
            volume: 0.0,
            fade: frames(1000),
            at: None,
        })
        .unwrap();
    let ramp = pull(&mut mixer, 1000);
    assert!(ramp[500] > 0.0 && ramp[500] < 1.0);
    assert_eq!(pull(&mut mixer, 1), [0.0]);
}

#[test]
fn stop_fades_then_removes_the_track() {
    let (mut mixer, handle, mut ended) = mixer_with_track();
    handle
        .send(TrackCommand::Stop {
            fade: frames(100),
            at: Some(frames(200)),
        })
        .unwrap();
    let out = pull(&mut mixer, 300);
    assert_eq!(out[150], 1.0);
    assert!(out[250] > 0.0 && out[250] < 1.0);
    assert!(ended.try_recv().is_err());
    assert_eq!(pull(&mut mixer, 1), [0.0]);
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));

    let (mut mixer, handle, mut ended) = mixer_with_track();
    pull(&mut mixer, 500);
    handle
        .send(TrackCommand::Stop {
            fade: frames(100),
            at: Some(frames(100)),
        })
        .unwrap();
    let out = pull(&mut mixer, 100);
    assert!(out[50] > 0.0 && out[50] < 1.0);
    assert!(ended.try_recv().is_err());
    pull(&mut mixer, 1);
    assert!(ended.try_recv().is_ok());

    let (mut mixer, handle, mut ended) = mixer_with_track();
    pull(&mut mixer, 10);
    handle
        .send(TrackCommand::Stop {
            fade: Duration::ZERO,
            at: None,
        })
        .unwrap();
    assert_eq!(pull(&mut mixer, 1), [0.0]);
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));
    assert!(!handle.send(TrackCommand::SetLoops(true)).unwrap());
}

#[test]
fn trigger_fires_at_its_frame_even_when_a_stop_lands_there() {
    let (mut mixer, handle, _) = mixer_with_track();
    let (callback, mut fired) = TrackCallback::oneshot();
    handle
        .send(TrackCommand::AddTrigger {
            at: frames(100),
            callback,
        })
        .unwrap();
    pull(&mut mixer, 100);
    assert!(fired.try_recv().is_err());
    pull(&mut mixer, 1);
    assert!(fired.try_recv().is_ok());

    let (mut mixer, handle, mut ended) = mixer_with_track();
    let (callback, mut fired) = TrackCallback::oneshot();
    handle
        .send(TrackCommand::AddTrigger {
            at: frames(100),
            callback,
        })
        .unwrap();
    handle
        .send(TrackCommand::Stop {
            fade: Duration::ZERO,
            at: Some(frames(100)),
        })
        .unwrap();
    pull(&mut mixer, 101);
    assert!(fired.try_recv().is_ok());
    assert_eq!(ended.try_recv(), Ok(StopReason::Stopped));
}
