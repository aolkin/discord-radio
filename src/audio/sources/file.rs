use crate::audio::SAMPLE_RATE;
use crate::audio::codec::opened_audio::OpenedAudio;
use crate::audio::frame::Frame;
use crate::audio::sources::{AudioSource, Seekable};
use anyhow::Context;
use std::path::Path;
use std::time::{Duration, Instant};
use symphonia::core::codecs::audio::AudioDecoder;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo};
use symphonia::core::units::Time;

pub struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    sample_buf: Vec<f32>,
    current_frame_idx: usize,
    sample_rate: u32,
    channels: usize,
    file_path: String,
    read_time: Duration,
}

impl SymphoniaSource {
    pub fn from_file(path: impl AsRef<Path>, required_sample_rate: u32) -> anyhow::Result<Self> {
        let path_str = path.as_ref().to_string_lossy().to_string();
        let file = std::fs::File::open(&path).with_context(|| format!("opening {path_str}"))?;
        let extension = path.as_ref().extension().and_then(|e| e.to_str());

        let audio = OpenedAudio::open(Box::new(file), extension)?;
        let sample_rate = audio.require_sample_rate(required_sample_rate)?;
        let decoder = audio.make_decoder()?;
        let channels = audio.channels().unwrap_or(2);

        tracing::debug!(
            "Loaded audio file: {} (sample rate: {}Hz, channels: {})",
            path_str,
            sample_rate,
            channels
        );

        Ok(Self {
            format: audio.format,
            decoder,
            track_id: audio.track.id,
            sample_buf: Vec::new(),
            current_frame_idx: 0,
            sample_rate,
            channels,
            file_path: path_str,
            read_time: Duration::ZERO,
        })
    }

    /// Decodes the next packet of the track into `sample_buf`. Returns
    /// `false` at the end of the stream.
    fn decode_next_packet(&mut self) -> Result<bool, SymphoniaError> {
        loop {
            let read_start = Instant::now();
            let packet = self.format.next_packet();
            self.read_time += read_start.elapsed();
            let Some(packet) = packet? else {
                return Ok(false);
            };

            if packet.track_id != self.track_id {
                continue;
            }

            let audio_buf = self.decoder.decode(&packet)?;
            // Skip empty buffers (can happen after seeking)
            if audio_buf.frames() == 0 {
                continue;
            }

            audio_buf.copy_to_vec_interleaved(&mut self.sample_buf);
            self.current_frame_idx = 0;
            return Ok(true);
        }
    }

    fn restart(&mut self) {
        // Try to seek to beginning first
        if self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::ZERO,
                    track_id: None,
                },
            )
            .is_ok()
        {
            self.decoder.reset();
            self.current_frame_idx = 0;
            self.sample_buf.clear();
            tracing::debug!("Reset audio source by seeking to beginning");
            return;
        }

        // If seek fails, recreate from file
        tracing::debug!("Seek failed, recreating audio source from file");
        match Self::from_file(&self.file_path, self.sample_rate) {
            Ok(new_source) => {
                *self = new_source;
            }
            Err(e) => {
                tracing::error!(
                    "Failed to reset audio source for '{}': {}",
                    self.file_path,
                    e
                );
            }
        }
    }
}

impl AudioSource for SymphoniaSource {
    fn take_read_time(&mut self) -> Duration {
        std::mem::take(&mut self.read_time)
    }
}

impl Iterator for SymphoniaSource {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        // Need to decode if we don't have a buffer or have consumed current buffer
        let needs_decode = self.current_frame_idx >= self.sample_buf.len() / self.channels;

        if needs_decode && !self.decode_next_packet().unwrap_or(false) {
            return None;
        }

        let channels = self.channels;
        let samples = &self.sample_buf;
        let num_frames = samples.len() / channels;

        if self.current_frame_idx >= num_frames {
            tracing::warn!(
                "Frame index {} >= num_frames {} (buf.len={}, channels={})",
                self.current_frame_idx,
                num_frames,
                samples.len(),
                channels
            );
            return None;
        }

        let frame = if channels == 1 {
            let mono = samples[self.current_frame_idx];
            Frame::mono(mono)
        } else if channels >= 2 {
            let left = samples[self.current_frame_idx * channels];
            let right = samples[self.current_frame_idx * channels + 1];
            [left, right].into()
        } else {
            tracing::error!("Unexpected channel count: {}", channels);
            return None;
        };

        self.current_frame_idx += 1;
        Some(frame)
    }
}

impl Seekable for SymphoniaSource {
    fn seek(&mut self, position: Duration) -> anyhow::Result<()> {
        let time = Time::try_from_secs_f64(position.as_secs_f64())
            .context("Seek position out of range")?;

        self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: None,
            },
        )?;

        // Reset decoder to clear any buffered state
        self.decoder.reset();

        // Reset buffer state after seek
        self.current_frame_idx = 0;
        self.sample_buf.clear();

        Ok(())
    }

    fn reset(&mut self) {
        let start = Instant::now();
        let read_time = self.read_time;
        self.restart();
        self.read_time = read_time + start.elapsed();
    }
}

pub fn open_track_source(
    path: &str,
    start_position: Option<Duration>,
) -> anyhow::Result<Box<dyn AudioSource>> {
    let mut source = SymphoniaSource::from_file(path, SAMPLE_RATE)?;
    if let Some(pos) = start_position {
        source.seek(pos)?;
    }
    Ok(Box::new(source))
}

#[cfg(test)]
mod tests {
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
            convert_upload(std::io::Cursor::new(wav_bytes(frames)), "wav", RATE)
                .unwrap()
                .is_none()
        );
        assert!(
            convert_upload(std::io::Cursor::new(wav_bytes(frames)), "wav", 44100)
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
        assert!(source.take_read_time() > Duration::ZERO);
        assert_eq!(source.take_read_time(), Duration::ZERO);

        source.reset();
        assert!(source.take_read_time() > Duration::ZERO);
        assert_eq!(source.next(), Some(Frame::default()));

        source.seek(Duration::from_millis(50)).unwrap();
        let mut remaining = 0;
        while source.next().is_some() {
            remaining += 1;
        }
        assert!((frames - 2400..frames).contains(&remaining));

        std::fs::remove_file(path).unwrap();
    }
}
