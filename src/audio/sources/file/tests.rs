use super::*;
use crate::audio::codec::convert::convert_upload;

const RATE: u32 = 48000;

/// 16-bit stereo PCM WAV holding `frames` frames of a ramp.
fn wav_bytes(frames: u32) -> Vec<u8> {
    let data_len = frames * 4;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let sample = (i as i16).wrapping_mul(10);
        wav.extend_from_slice(&sample.to_le_bytes());
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[test]
fn decodes_seeks_and_resets_wav() {
    let frames = 4800;
    assert!(
        convert_upload(wav_bytes(frames), "wav", RATE)
            .unwrap()
            .is_none()
    );
    assert!(
        convert_upload(wav_bytes(frames), "wav", 44100)
            .unwrap()
            .is_some()
    );

    let path = std::env::temp_dir().join(format!("decoder_test_{}.wav", std::process::id()));
    std::fs::write(&path, wav_bytes(frames)).unwrap();
    let mut source = SymphoniaSource::from_file(&path, RATE).unwrap();

    let mut count = 0;
    while source.next().is_some() {
        count += 1;
    }
    assert_eq!(count, frames);

    source.reset();
    assert_eq!(source.next(), Some(Frame::default()));

    source.seek(Duration::from_millis(50)).unwrap();
    let mut remaining = 0;
    while source.next().is_some() {
        remaining += 1;
    }
    assert!((frames - 2400..frames).contains(&remaining));

    std::fs::remove_file(path).unwrap();
}
