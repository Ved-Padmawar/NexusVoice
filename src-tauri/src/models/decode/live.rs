//! Decoding a recording while it is spoken, so little is left when it ends.

use crate::models::preprocess::To16k;
use crate::models::vad::SilenceGate;
use crate::models::{Hints, TranscriptionEngine};

use super::local_agreement::LocalAgreementSession;
use super::streaming::Streamed;

/// New audio worth a feed is this fraction of a second: each one is a round
/// trip to the engine's worker.
const FEEDS_PER_SEC: usize = 10;

pub trait LiveAudio {
    /// Known once there is audio.
    fn sample_rate(&self) -> u32;

    fn is_live(&self) -> bool;

    /// The samples after `from`, once `ready` accepts how many there are in all
    /// or the audio ends. Waits only briefly.
    fn next(&self, from: usize, ready: &dyn Fn(usize) -> bool) -> Next;
}

pub enum Next {
    Audio(Vec<f32>),
    Nothing,
    Ended(Vec<f32>),
    /// Somebody else needs the engine.
    GiveWay,
}

#[derive(Default)]
pub enum Live {
    /// The whole recording is still to be decoded.
    #[default]
    Nothing,
    Agreed(Box<LocalAgreementSession>),
    Streamed(Streamed),
}

/// The text so far, as settled and still-open parts.
pub type Text = (String, String);

/// Decode `audio` on the path its model takes; blocks until the audio ends.
/// `None` when it gave way. `show` gets the text after every look at the
/// audio, and whether it changed.
pub fn decode_live(
    engine: &TranscriptionEngine,
    audio: &impl LiveAudio,
    hints: &Hints,
    show: &mut impl FnMut(bool, &Text),
) -> Option<Live> {
    if engine.supports_streaming() {
        stream(engine, audio, hints, show)
    } else {
        agree(engine, audio, hints, show)
    }
}

/// Hand `feed` the recording as 16 kHz audio while it comes in, until it ends,
/// which the flag marks. `None` when it gave way.
pub fn follow_16k(
    audio: &impl LiveAudio,
    mut feed: impl FnMut(Result<Vec<f32>, String>, bool),
) -> Option<()> {
    let mut converter = None;
    let mut taken = 0;
    loop {
        let min_feed = audio.sample_rate() as usize / FEEDS_PER_SEC;
        let (chunk, ended) = match audio.next(taken, &|len| len > taken + min_feed) {
            Next::Audio(chunk) => (chunk, false),
            Next::Nothing => (Vec::new(), false),
            Next::Ended(chunk) => (chunk, true),
            Next::GiveWay => return None,
        };
        taken += chunk.len();
        feed(convert(&mut converter, audio, &chunk, ended), ended);
        if ended {
            return Some(());
        }
    }
}

fn convert(
    converter: &mut Option<To16k>,
    audio: &impl LiveAudio,
    chunk: &[f32],
    last: bool,
) -> Result<Vec<f32>, String> {
    let converter = match converter {
        Some(converter) => converter,
        None if chunk.is_empty() => return Ok(Vec::new()),
        None => converter.insert(To16k::new(audio.sample_rate())?),
    };
    let mut pcm = converter.push(chunk)?;
    if last {
        pcm.extend(converter.finish()?);
    }
    Ok(pcm)
}

fn stream(
    engine: &TranscriptionEngine,
    audio: &impl LiveAudio,
    hints: &Hints,
    show: &mut impl FnMut(bool, &Text),
) -> Option<Live> {
    // Marked before the check: a cancel after it still stops this stream.
    let mark = engine.cancel_mark();
    if !audio.is_live() {
        return Some(Live::Nothing);
    }
    let mut stream = match engine.stream(mark, hints) {
        Ok(stream) => stream,
        Err(e) => {
            log::warn!("{e}");
            return Some(Live::Nothing);
        }
    };
    log::info!("decoding via streaming");
    // Long silence makes streaming models invent or drop words.
    let mut gate = SilenceGate::default();
    let mut text = Text::default();
    follow_16k(audio, |pcm, ended| {
        let changed = match pcm {
            Ok(pcm) => {
                let mut speech = gate.push(&pcm);
                if ended {
                    speech.extend(gate.finish());
                }
                !speech.is_empty() && stream.feed(&speech)
            }
            Err(e) => {
                stream.drop_chunk(&e);
                false
            }
        };
        if changed {
            text = stream.partial();
        }
        show(changed, &text);
    })?;
    Some(stream.finalize().map_or(Live::Nothing, Live::Streamed))
}

fn agree(
    engine: &TranscriptionEngine,
    audio: &impl LiveAudio,
    hints: &Hints,
    show: &mut impl FnMut(bool, &Text),
) -> Option<Live> {
    if !audio.is_live() {
        return Some(Live::Nothing);
    }
    log::info!("decoding via local-agreement");
    let mut session = LocalAgreementSession::new();
    let mut text = Text::default();
    let mut seen = 0;
    loop {
        // `seen` paces the polls that decode nothing, as in leading silence.
        let ready = |len| {
            let rate = audio.sample_rate();
            len > seen + rate as usize / FEEDS_PER_SEC && session.would_decode(len, rate)
        };
        let chunk = match audio.next(session.fed(), &ready) {
            Next::Audio(chunk) => Some(chunk),
            Next::Nothing => None,
            Next::Ended(_) => return Some(Live::Agreed(Box::new(session))),
            Next::GiveWay => return None,
        };
        // As in `stream`: marked before the check.
        let mark = engine.provisional_mark();
        if !audio.is_live() {
            return Some(Live::Agreed(Box::new(session)));
        }
        let changed = chunk.is_some_and(|chunk| {
            seen = session.fed() + chunk.len();
            session.poll(&chunk, audio.sample_rate(), engine, mark, hints);
            let newer = session.partial();
            let changed = newer != text;
            text = newer;
            changed
        });
        show(changed, &text);
    }
}
