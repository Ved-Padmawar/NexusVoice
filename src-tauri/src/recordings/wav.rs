//! The format saved recordings are kept in: 16 kHz mono 16-bit WAV. Lossless
//! at the rate the speech models take, so re-transcribing hears what dictation
//! did, for about 1.9 MB a minute.

use std::fs::File;
use std::io::{BufWriter, Cursor};
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

pub const SAMPLE_RATE: u32 = 16_000;

const SPEC: WavSpec = WavSpec {
    channels: 1,
    sample_rate: SAMPLE_RATE,
    bits_per_sample: 16,
    sample_format: SampleFormat::Int,
};

#[allow(clippy::cast_possible_truncation)] // clamped to the i16 range
fn to_pcm(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

pub fn encode(samples: &[f32]) -> Result<Vec<u8>, String> {
    let fail = |e: hound::Error| format!("couldn't encode audio: {e}");
    let mut bytes = Cursor::new(Vec::with_capacity(samples.len() * 2 + 44));
    let mut writer = WavWriter::new(&mut bytes, SPEC).map_err(fail)?;
    for sample in samples {
        writer.write_sample(to_pcm(*sample)).map_err(fail)?;
    }
    writer.finalize().map_err(fail)?;
    Ok(bytes.into_inner())
}

/// A WAV written as its audio arrives, for recordings too long to hold. Every
/// append updates the header, so a file left by a crash still plays up to the
/// last one.
pub struct Appender {
    writer: WavWriter<BufWriter<File>>,
    samples: u64,
}

impl Appender {
    pub fn create(path: &Path) -> Result<Self, String> {
        let fail = |e: hound::Error| format!("couldn't start the recording file: {e}");
        let file = File::create(path).map_err(|e| fail(e.into()))?;
        let writer = WavWriter::new(BufWriter::new(file), SPEC).map_err(fail)?;
        Ok(Self { writer, samples: 0 })
    }

    pub fn append(&mut self, samples: &[f32]) -> Result<(), String> {
        let fail = |e: hound::Error| format!("couldn't write the recording: {e}");
        for sample in samples {
            self.writer.write_sample(to_pcm(*sample)).map_err(fail)?;
        }
        self.writer.flush().map_err(fail)?;
        self.samples += samples.len() as u64;
        Ok(())
    }

    /// Finish the file; the samples written.
    pub fn finish(self) -> Result<u64, String> {
        self.writer
            .finalize()
            .map_err(|e| format!("couldn't finish the recording: {e}"))?;
        Ok(self.samples)
    }
}

/// Samples of a file written by [`encode`].
pub fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let fail = |e: hound::Error| format!("couldn't decode audio: {e}");
    WavReader::new(Cursor::new(bytes))
        .map_err(fail)?
        .samples::<i16>()
        .map(|s| s.map(|s| f32::from(s) / f32::from(i16::MAX)).map_err(fail))
        .collect()
}

/// How many samples the file at `path` holds, by its header.
pub fn samples_in(path: &Path) -> Result<u64, String> {
    WavReader::open(path)
        .map(|reader| u64::from(reader.duration()))
        .map_err(|e| format!("couldn't read the recording: {e}"))
}

#[cfg(test)]
#[allow(clippy::cast_precision_loss, clippy::float_cmp)]
#[path = "../../tests/unit/recordings/wav.rs"]
mod tests;
