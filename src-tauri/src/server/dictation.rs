//! One dictation on the server: its audio out as Opus, its words back.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use opusic_c::{Application, Bitrate, Channels, Encoder, SampleRate};
use tokio_tungstenite::tungstenite::Message as Frame;

use super::protocol::{ClientMessage, SAMPLE_RATE};
use super::{Server, LOST};

/// 20 ms, the frame Opus is tuned for.
const FRAME: usize = SAMPLE_RATE as usize / 50;
/// Transparent for 16 kHz speech.
const BITRATE: u32 = 32_000;
/// The largest packet libopus recommends room for.
const MAX_PACKET_BYTES: usize = 4000;
/// How often a wait for the answer checks whether it was called off.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// The server's answer to a finished dictation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    /// `false` when the end of the recording may be missing.
    pub complete: bool,
    /// Voice detection found speech that no words came from.
    pub heard_speech: bool,
    /// The transcript's language, if known.
    pub language: Option<String>,
}

pub type Answer = Result<Transcript, String>;

/// What the server says about a dictation. Nothing follows the answer.
pub enum Heard {
    /// The text so far, as settled and still-open parts.
    Partial(String, String),
    Answer(Answer),
}

/// A dictation in progress. Dropping it unanswered cancels it on the server.
pub struct Dictation<'a> {
    server: &'a Server,
    id: u32,
    heard: Receiver<Heard>,
    /// An answer that came before the audio ended: the dictation failed.
    early: Option<Answer>,
    opus: Encoder,
    /// Samples short of a whole frame.
    pending: Vec<f32>,
}

impl<'a> Dictation<'a> {
    pub(super) fn new(server: &'a Server, id: u32, heard: Receiver<Heard>, opus: Encoder) -> Self {
        Self {
            server,
            id,
            heard,
            early: None,
            opus,
            pending: Vec::with_capacity(FRAME),
        }
    }

    /// Send 16 kHz audio.
    pub fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        self.pending.extend_from_slice(samples);
        let (frames, rest) = self.pending.as_chunks::<FRAME>();
        for frame in frames {
            let packet = encode(&mut self.opus, self.id, frame)?;
            self.server.send(Frame::binary(packet));
        }
        self.pending = rest.to_vec();
        Ok(())
    }

    /// The text so far, if it changed since the last call.
    pub fn partial(&mut self) -> Option<(String, String)> {
        let mut newest = None;
        for heard in self.heard.try_iter() {
            match heard {
                Heard::Partial(committed, tentative) => newest = Some((committed, tentative)),
                Heard::Answer(answer) => self.early = Some(answer),
            }
        }
        newest
    }

    /// End the audio and wait for the answer, until `cancelled`.
    pub fn finish(mut self, cancelled: impl Fn() -> bool) -> Answer {
        if !self.pending.is_empty() {
            self.push(&vec![0.0; FRAME - self.pending.len()])?;
        }
        self.server.tell(&ClientMessage::Finish { id: self.id });
        if let Some(answer) = self.early.take() {
            return answer;
        }
        loop {
            if cancelled() {
                return Err("The dictation was cancelled.".to_string());
            }
            match self.heard.recv_timeout(CANCEL_POLL) {
                Ok(Heard::Answer(answer)) => return answer,
                Ok(Heard::Partial(..)) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(LOST.to_string()),
            }
        }
    }
}

impl Drop for Dictation<'_> {
    fn drop(&mut self) {
        self.server.cancel(self.id);
    }
}

pub(super) fn encoder() -> Result<Encoder, String> {
    let unavailable = |e| format!("Opus encoder unavailable: {e:?}");
    let mut opus = Encoder::new(Channels::Mono, SampleRate::Hz16000, Application::Voip)
        .map_err(unavailable)?;
    opus.set_bitrate(Bitrate::Value(BITRATE))
        .map_err(unavailable)?;
    Ok(opus)
}

/// A binary frame of the protocol: the dictation's id, then the packet.
fn encode(opus: &mut Encoder, id: u32, frame: &[f32; FRAME]) -> Result<Vec<u8>, String> {
    let mut out = id.to_le_bytes().to_vec();
    let header = out.len();
    out.resize(header + MAX_PACKET_BYTES, 0);
    let len = opus
        .encode_float_to_slice(frame, &mut out[header..])
        .map_err(|e| format!("Opus could not encode the audio: {e:?}"))?;
    out.truncate(header + len);
    Ok(out)
}
