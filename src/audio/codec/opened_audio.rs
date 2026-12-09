use anyhow::{Context, bail};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, Track, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

/// A probed audio container with its default audio track selected.
pub struct OpenedAudio {
    pub format: Box<dyn FormatReader>,
    pub track: Track,
    params: AudioCodecParameters,
}

impl OpenedAudio {
    /// Probes `source` for a container format, using `extension` as a hint.
    pub fn open(source: Box<dyn MediaSource>, extension: Option<&str>) -> anyhow::Result<Self> {
        let mss = MediaSourceStream::new(source, Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = extension {
            hint.with_extension(extension);
        }

        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .context("Unrecognized audio format")?;
        let track = format
            .default_track(TrackType::Audio)
            .context("No default audio track found")?
            .clone();
        let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
            bail!("No default audio track found");
        };

        Ok(Self {
            format,
            track,
            params,
        })
    }

    pub fn sample_rate(&self) -> anyhow::Result<u32> {
        self.params
            .sample_rate
            .context("Audio file has no sample rate")
    }

    pub fn channels(&self) -> Option<usize> {
        self.params.channels.as_ref().map(|ch| ch.count())
    }

    /// Fails unless the track's sample rate is `required_sample_rate`.
    pub fn require_sample_rate(&self, required_sample_rate: u32) -> anyhow::Result<u32> {
        let sample_rate = self.sample_rate()?;
        if sample_rate != required_sample_rate {
            bail!(
                "Audio file has sample rate {sample_rate}Hz, but {required_sample_rate}Hz is required. Please resample the file first."
            );
        }
        Ok(sample_rate)
    }

    pub fn make_decoder(&self) -> anyhow::Result<Box<dyn AudioDecoder>> {
        symphonia::default::get_codecs()
            .make_audio_decoder(&self.params, &AudioDecoderOptions::default())
            .context("Unsupported audio codec")
    }

    /// Decodes the first packet of the track, so a file that probes but
    /// cannot be decoded fails.
    pub fn decode_first_packet(&mut self) -> anyhow::Result<()> {
        let mut decoder = self.make_decoder()?;
        loop {
            let packet = self
                .format
                .next_packet()
                .context("Reading the first packet")?
                .context("Audio file has no packets")?;
            if packet.track_id == self.track.id {
                decoder
                    .decode(&packet)
                    .context("Decoding the first packet")?;
                return Ok(());
            }
        }
    }
}
