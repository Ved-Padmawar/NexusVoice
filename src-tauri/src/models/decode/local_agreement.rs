//! Decode path for single-shot models: a growing window confirmed with
//! `LocalAgreement-2`.
//!
//! The active window is re-decoded whenever [`MIN_NEW_AUDIO_SECS`] of new audio
//! arrives; re-decoding the same audio is what lets a later pass revise an
//! earlier guess.
//!
//! Committing and trimming are separate. Words are committed once two
//! consecutive hypotheses agree on them and are never revised; trimming only
//! drops audio already behind the committed text, so a trim that finds no cut
//! point costs compute, never text.
//!
//! Based on ÚFAL's `whisper_streaming` (<https://github.com/ufal/whisper_streaming>;
//! Macháček et al., 2023).

use crate::engine::CancelMark;
use crate::models::preprocess::To16k;
use crate::models::transcript::{join_words, Word};
use crate::models::vad;
use crate::models::{Decoded, Pass, TimedSegment, TranscriptionEngine};

const MIN_NEW_AUDIO_SECS: f64 = 1.0;
const MAX_NEW_AUDIO_SECS: f64 = 5.0;
/// Share of real time the decodes while recording may occupy.
const DUTY_CYCLE: f64 = 0.5;
/// Well under the 15 s reference default: keeps mid-recording decodes cheap on Vulkan.
const TRIM_AFTER_SECS: f64 = 8.0;
/// Window length past which a trim with no segment boundary cuts at a pause.
const FORCE_TRIM_SECS: f64 = 12.0;
/// Without word times, a pause cut may reach only `1 / PAUSE_COVERAGE_DIVISOR`
/// of the speech the committed words are estimated to cover; the margin absorbs
/// uneven pace.
const PAUSE_COVERAGE_DIVISOR: usize = 2;
/// Consecutive non-speech frames (~300 ms) that count as a pause. Parakeet V3
/// often returns nothing for a window that opens in speech or a shorter gap.
const PAUSE_FRAMES: usize = 19;
/// Audio a trim must leave behind — decoders need ≥1 s.
const MIN_WINDOW_SECS: f64 = 2.0;
const PROMPT_TAIL_WORDS: usize = 30;
/// One word edit allowed per this many restated words; shorter runs match exactly.
const OVERLAP_WORDS_PER_EDIT: usize = 4;

const VAD_PAD_FRAMES: usize = 2;

pub struct FinalText {
    pub text: String,
    /// `false` when the end of the recording may be missing.
    pub complete: bool,
}

impl FinalText {
    const fn complete(text: String) -> Self {
        Self {
            text,
            complete: true,
        }
    }

    const fn partial(text: String) -> Self {
        Self {
            text,
            complete: false,
        }
    }
}

/// One recording's local-agreement state. Created when recording starts,
/// polled by the local-agreement worker, consumed by [`finalize`].
#[derive(Default)]
pub struct LocalAgreementSession {
    /// Words confirmed by LocalAgreement-2, in order. Never revised.
    committed: Vec<Word>,
    committed_norm: Vec<String>,
    /// Native-rate buffer index where the active window starts.
    window_start: usize,
    /// Native-rate samples already converted.
    fed: usize,
    converter: Option<To16k>,
    window_16k: Vec<f32>,
    /// Native-rate buffer length at the last decode; gates decode cadence.
    decoded_len: usize,
    last_decode_secs: f64,
    prev_norm: Vec<String>,
    /// Leading hypothesis words that restate committed text.
    hyp_committed: usize,
    /// The window was last cut at a pause, so how much committed text it
    /// still covers is unknown until the next decode.
    pause_cut: bool,
    segments: Vec<TimedSegment>,
    lead_trimmed: bool,
    leading_speech: LeadingSpeech,
}

impl LocalAgreementSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub const fn fed(&self) -> usize {
        self.fed
    }

    /// Whether [`Self::poll`] would decode a buffer of `total_len` samples.
    pub fn would_decode(&self, total_len: usize, native_rate: u32) -> bool {
        if native_rate == 0 {
            return false;
        }
        let new_samples = total_len.saturating_sub(self.decoded_len.max(self.window_start));
        to_secs(new_samples, native_rate) >= self.decode_gate_secs()
    }

    fn decode_gate_secs(&self) -> f64 {
        (self.last_decode_secs / DUTY_CYCLE).clamp(MIN_NEW_AUDIO_SECS, MAX_NEW_AUDIO_SECS)
    }

    fn ingest(&mut self, new_audio: &[f32], native_rate: u32) -> Result<(), String> {
        let converter = match self.converter.as_mut() {
            Some(converter) => converter,
            None => self.converter.insert(To16k::new(native_rate)?),
        };
        self.window_16k.extend(converter.push(new_audio)?);
        self.fed += new_audio.len();
        Ok(())
    }

    /// A failed conversion leaves the filter state unknown: refeed from the window start.
    fn restart_conversion(&mut self) {
        self.converter = None;
        self.window_16k.clear();
        self.fed = self.window_start;
        self.leading_speech = LeadingSpeech::default();
    }

    fn advance_window(&mut self, new_start: usize, native_rate: u32) {
        let dropped = (new_start - self.window_start) * 16_000 / native_rate as usize;
        self.window_16k.drain(..dropped.min(self.window_16k.len()));
        self.window_start = new_start;
    }

    /// One local-agreement step over `new_audio`, the native-rate buffer from
    /// [`Self::fed`] on, in the recording's saved `language`. Decodes
    /// synchronously — call from a blocking thread.
    pub fn poll(
        &mut self,
        new_audio: &[f32],
        native_rate: u32,
        engine: &TranscriptionEngine,
        mark: CancelMark,
        language: Option<&str>,
    ) {
        if let Err(e) = self.ingest(new_audio, native_rate) {
            log::warn!("local-agreement pass skipped: {e}");
            self.restart_conversion();
            return;
        }
        let total_len = self.fed;
        if !self.lead_trimmed {
            // `decoded_len` stays put so the next poll re-checks the grown buffer.
            let Some(skip_16k) = self.leading_speech.scan(&self.window_16k) else {
                return;
            };
            self.window_start += from_16k(skip_16k, native_rate);
            self.window_16k.drain(..skip_16k);
            self.lead_trimmed = true;
            // The gate counted the silence just cut: wait for enough speech.
            if !self.would_decode(total_len, native_rate) {
                return;
            }
        }
        self.decoded_len = total_len;

        let leveled = crate::models::preprocess::normalize_level(&self.window_16k);
        if leveled.is_empty() {
            return;
        }

        let prompt = self.prompt();
        let started = std::time::Instant::now();
        let segments = match engine.transcribe_segments(
            mark,
            &leveled,
            &prompt,
            Pass::Provisional,
            language,
        ) {
            Ok(decoded) => decoded.segments,
            Err(e) => {
                // A stop on release is normal; the engine logs real failures.
                log::debug!("local-agreement decode dropped: {e}");
                return;
            }
        };
        self.last_decode_secs = started.elapsed().as_secs_f64();
        // Models return nothing for speech now and then: the last hypothesis
        // still stands.
        if segments.is_empty() {
            return;
        }
        log::debug!(
            "local-agreement decode: {:.1}s window in {}ms, {} segments",
            to_secs(total_len - self.window_start, native_rate),
            started.elapsed().as_millis(),
            segments.len(),
        );

        self.segments = segments;
        self.absorb();

        self.trim(total_len, native_rate);
    }

    /// Transcript so far, split into LocalAgreement-confirmed text and the
    /// hypothesis tail still open to revision.
    pub fn partial(&self) -> (String, String) {
        let mut pending = self
            .segments
            .iter()
            .flat_map(|s| &s.words)
            .skip(self.hyp_committed)
            .peekable();
        let tentative = if pending.peek().is_none() {
            String::new()
        } else {
            format!(" {}", join_words(pending).trim())
        };
        (self.text(), tentative)
    }

    /// Align away what the hypothesis restates, then commit what two hypotheses
    /// now agree on.
    fn absorb(&mut self) {
        let hyp: Vec<&Word> = self.segments.iter().flat_map(|s| &s.words).collect();
        let norm: Vec<String> = hyp.iter().map(|w| normalize_word(&w.text)).collect();

        let overlap = trailing_overlap(&self.committed_norm, &norm, self.in_window());
        let fresh_norm = &norm[overlap..];
        let agreed = common_prefix_len(&self.prev_norm, fresh_norm);

        for (word, n) in hyp[overlap..overlap + agreed]
            .iter()
            .zip(&fresh_norm[..agreed])
        {
            self.committed.push((*word).clone());
            self.committed_norm.push(n.clone());
        }
        self.prev_norm = fresh_norm[agreed..].to_vec();
        self.hyp_committed = overlap + agreed;
        self.pause_cut = false;
    }

    /// Committed words the window's audio still covers, if known.
    fn in_window(&self) -> Option<usize> {
        (!self.pause_cut).then_some(self.hyp_committed)
    }

    fn text(&self) -> String {
        join_words(&self.committed)
    }

    #[cfg(test)]
    fn set_committed(&mut self, words: &[&str]) {
        self.committed = words
            .iter()
            .map(|t| Word {
                text: (*t).to_string(),
                end_cs: None,
            })
            .collect();
        self.committed_norm = words.iter().map(|t| normalize_word(t)).collect();
    }

    /// Committed text whose audio has scrolled out of the window. Prompting with
    /// text the window still covers makes the model skip re-transcribing it.
    fn prompt(&self) -> String {
        let outside = self.committed.len() - self.hyp_committed.min(self.committed.len());
        let start = outside.saturating_sub(PROMPT_TAIL_WORDS);
        join_words(&self.committed[start..outside])
    }

    /// Drop audio the committed text already covers: cut at a segment boundary,
    /// else at a pause. Never between two words of a phrase: a decode that
    /// opens mid-phrase often comes back empty.
    fn trim(&mut self, total_len: usize, native_rate: u32) {
        let window_secs = to_secs(total_len - self.window_start, native_rate);
        if window_secs <= TRIM_AFTER_SECS || self.trim_at_segment(total_len, native_rate) {
            return;
        }
        if window_secs > FORCE_TRIM_SECS && !self.trim_at_timed_pause(native_rate) {
            self.trim_at_pause(native_rate);
        }
    }

    /// Cut at the last completed segment boundary inside the committed prefix.
    /// Purely a buffer cut — the text is already committed. The last segment
    /// never qualifies: it is still growing.
    fn trim_at_segment(&mut self, total_len: usize, native_rate: u32) -> bool {
        let mut cum_words = 0;
        let mut cut: Option<(usize, usize, i64)> = None; // (segment idx, words, end_ms)
        for (i, seg) in self
            .segments
            .iter()
            .enumerate()
            .take(self.segments.len().saturating_sub(1))
        {
            cum_words += seg.words.len();
            let Some(end_ms) = seg.end_ms else {
                continue;
            };
            if cum_words > self.hyp_committed {
                continue;
            }
            let boundary = self.window_start + from_ms(end_ms, native_rate);
            if to_secs(total_len.saturating_sub(boundary), native_rate) >= MIN_WINDOW_SECS {
                cut = Some((i, cum_words, end_ms));
            }
        }

        let Some((idx, words, end_ms)) = cut else {
            return false;
        };
        self.advance_window(
            self.window_start + from_ms(end_ms, native_rate),
            native_rate,
        );
        self.segments.drain(..=idx);
        self.hyp_committed -= words;
        true
    }

    /// Cut at the last pause between committed words. Their end times say
    /// exactly which of them the cut drops.
    fn trim_at_timed_pause(&mut self, native_rate: u32) -> bool {
        let Some(ends) = self
            .segments
            .iter()
            .flat_map(|s| &s.words)
            .map(|w| w.end_cs)
            .collect::<Option<Vec<i64>>>()
        else {
            return false;
        };
        let dropped = |cut: usize| {
            ends.iter()
                .take_while(|&&end| from_ms(end * 10, 16_000) <= cut)
                .count()
        };
        let len = self.window_16k.len();
        let Some(cut) = last_pause(&vad::speech_frames(&self.window_16k), |cut, _| {
            to_secs(len - cut, 16_000) >= MIN_WINDOW_SECS
                && (1..=self.hyp_committed).contains(&dropped(cut))
        }) else {
            return false;
        };

        let words = dropped(cut);
        self.advance_window(self.window_start + from_16k(cut, native_rate), native_rate);
        let mut left = words;
        for segment in &mut self.segments {
            let n = left.min(segment.words.len());
            segment.words.drain(..n);
            left -= n;
        }
        self.segments.retain(|s| !s.words.is_empty());
        self.hyp_committed -= words;
        true
    }

    /// Last resort when nothing has usable times: cut at a pause the committed
    /// text covers (see [`PAUSE_COVERAGE_DIVISOR`]). Silence splits no word,
    /// and restated committed text is aligned away by [`Self::absorb`]. The
    /// hypothesis no longer matches the audio, so it is dropped, but
    /// `prev_norm` stays: resetting it at every cut would stop two hypotheses
    /// from ever agreeing.
    fn trim_at_pause(&mut self, native_rate: u32) -> bool {
        let hyp_words: usize = self.segments.iter().map(|s| s.words.len()).sum();
        let Some(cut) = last_covered_pause(&self.window_16k, self.hyp_committed, hyp_words) else {
            return false;
        };
        self.advance_window(self.window_start + from_16k(cut, native_rate), native_rate);
        self.segments.clear();
        self.hyp_committed = 0;
        self.pause_cut = true;
        true
    }

    /// Decode the remaining window and append whatever follows the committed
    /// text. This pass re-covers committed audio, which is aligned away. `Err`
    /// means the audio could not be prepared, so the tail was never decoded.
    fn finish(
        mut self,
        new_audio: &[f32],
        native_rate: u32,
        engine: &TranscriptionEngine,
        language: Option<&str>,
    ) -> Result<FinalText, String> {
        if native_rate == 0 {
            return Ok(FinalText::complete(self.text()));
        }

        self.ingest(new_audio, native_rate)?;
        if let Some(converter) = self.converter.as_mut() {
            self.window_16k.extend(converter.finish()?);
        }
        // Decoding silence makes Whisper invent text ("Thanks for watching!").
        let speech = vad::compact_silence(&self.window_16k);
        if speech.is_empty() {
            return Ok(FinalText::complete(self.text()));
        }
        let leveled = crate::models::preprocess::normalize_level(&speech);

        let prompt = self.prompt();
        match engine.transcribe_segments(
            engine.cancel_mark(),
            &leveled,
            &prompt,
            Pass::Final,
            language,
        ) {
            Ok(Decoded {
                segments,
                truncated,
            }) => {
                let hyp: Vec<Word> = segments.into_iter().flat_map(|s| s.words).collect();
                let norm: Vec<String> = hyp.iter().map(|w| normalize_word(&w.text)).collect();
                // As in `poll`: an empty decode leaves the last hypothesis standing.
                if hyp.is_empty() {
                    let pending = self.segments.into_iter().flat_map(|s| s.words);
                    self.committed.extend(pending.skip(self.hyp_committed));
                    return Ok(FinalText {
                        text: join_words(&self.committed),
                        complete: !truncated,
                    });
                }
                let overlap = trailing_overlap(&self.committed_norm, &norm, self.in_window());
                self.committed.extend(hyp.into_iter().skip(overlap));
                Ok(FinalText {
                    text: self.text(),
                    complete: !truncated,
                })
            }
            Err(e) => {
                log::warn!("final decode failed: {e}");
                Ok(FinalText::partial(self.text()))
            }
        }
    }
}

/// Finalize a recording in the saved `language`: decode the audio the session
/// hasn't committed yet and return the transcript. No session decodes the whole
/// buffer in one pass. `Err` means the audio could not be prepared.
pub fn finalize(
    session: Option<LocalAgreementSession>,
    buffer: &[f32],
    native_rate: u32,
    engine: &TranscriptionEngine,
    language: Option<&str>,
) -> Result<FinalText, String> {
    let session = session.unwrap_or_default();
    let start = session.fed().min(buffer.len());
    session.finish(&buffer[start..], native_rate, engine, language)
}

/// How many leading words of `hypothesis` restate the tail of `committed`.
/// Re-decodes may reword it slightly ("as" → "ask not"), so a run need only
/// stay within [`OVERLAP_WORDS_PER_EDIT`].
///
/// `in_window` is how many committed words the window's audio still covers,
/// which the hypothesis restates give or take a reworded word or two. A run
/// that far from it is new speech repeating the last committed word, not the
/// seam; with no run that close, the count itself is the best guess. Unknown,
/// the longest run wins, each edit costing it the words that allow one: the
/// last committed word itself may be the reworded one ("misses" → "Mrs.").
fn trailing_overlap(
    committed: &[String],
    hypothesis: &[String],
    in_window: Option<usize>,
) -> usize {
    let Some(last) = committed.last() else {
        return 0;
    };
    let runs = (1..=hypothesis.len())
        .filter_map(|end| Some((end, tail_edits(committed, &hypothesis[..end])?)));
    match in_window {
        Some(expected) => runs
            .filter(|&(end, _)| hypothesis[end - 1] == *last)
            .map(|(end, _)| (end.abs_diff(expected), end))
            .filter(|&(off, _)| off <= expected / OVERLAP_WORDS_PER_EDIT)
            .min_by_key(|&(off, end)| (off, std::cmp::Reverse(end)))
            .map_or(expected.min(hypothesis.len()), |(_, end)| end),
        None => runs
            .max_by_key(|&(end, edits)| (end.saturating_sub(edits * OVERLAP_WORDS_PER_EDIT), end))
            .map_or(0, |(end, _)| end),
    }
}

/// Fewest word edits between `run` and a tail of `committed`, `None` over the
/// allowance. Back to front, so one pass covers every tail length.
fn tail_edits(committed: &[String], run: &[String]) -> Option<usize> {
    let longest_tail = (run.len() + run.len() / OVERLAP_WORDS_PER_EDIT).min(committed.len());
    let tail: Vec<&String> = committed.iter().rev().take(longest_tail).collect();
    // `row[k]`: edits between the last `k` committed words and the run so far.
    let mut row: Vec<usize> = (0..=tail.len()).collect();
    for (done, word) in run.iter().rev().enumerate() {
        let mut diagonal = row[0];
        row[0] = done + 1;
        for (k, committed_word) in tail.iter().enumerate() {
            let substitute = diagonal + usize::from(*committed_word != word);
            diagonal = row[k + 1];
            row[k + 1] = substitute.min(row[k] + 1).min(diagonal + 1);
        }
    }
    row.iter()
        .enumerate()
        .skip(1)
        .filter(|&(k, &edits)| edits * OVERLAP_WORDS_PER_EDIT <= k.max(run.len()))
        .map(|(_, &edits)| edits)
        .min()
}

/// Models flip "Okay," ↔ "okay" between decodes; agreement shouldn't reset over that.
fn normalize_word(word: &str) -> String {
    word.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

fn common_prefix_len(a: &[String], b: &[String]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

#[allow(clippy::cast_precision_loss)] // audio-sized buffers fit f64 exactly enough
fn to_secs(samples: usize, native_rate: u32) -> f64 {
    samples as f64 / f64::from(native_rate)
}

fn from_16k(samples_16k: usize, native_rate: u32) -> usize {
    samples_16k * native_rate as usize / 16_000
}

#[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)] // clamped non-negative; ms fits usize
fn from_ms(ms: i64, native_rate: u32) -> usize {
    (ms.max(0) as usize) * native_rate as usize / 1000
}

/// Scan each raw earshot frame once until the first speech onset. Partial
/// frames remain in the audio window until the next feed completes them.
#[derive(Default)]
struct LeadingSpeech {
    detector: Option<Box<earshot::Detector>>,
    scanned: usize,
    found: Option<usize>,
}

impl LeadingSpeech {
    fn scan(&mut self, samples_16k: &[f32]) -> Option<usize> {
        if self.found.is_some() {
            return self.found;
        }
        let frames = samples_16k[self.scanned..].as_chunks::<{ vad::FRAME }>().0;
        if frames.is_empty() {
            return None;
        }
        let detector = self
            .detector
            .get_or_insert_with(earshot::Detector::default_boxed);
        for frame in frames {
            let start = self.scanned;
            self.scanned += vad::FRAME;
            if detector.predict(frame.as_slice()).as_f32() >= vad::SPEECH_ENTER {
                self.found = Some(start.saturating_sub(VAD_PAD_FRAMES * vad::FRAME));
                self.detector = None;
                break;
            }
        }
        self.found
    }
}

/// First sample of confident speech in a 16 kHz buffer, padded back by
/// [`VAD_PAD_FRAMES`].
///
/// Only the lead-in is ever trimmed — marking the *end* of speech this way
/// silently truncates real dictation. Interior pauses are left alone.
fn lead_speech_offset(samples_16k: &[f32]) -> Option<usize> {
    // A trailing partial frame is ignored; at 16 ms it is below our padding.
    let first = vad::speech_frames(samples_16k).iter().position(|&s| s)?;

    let start = first.saturating_sub(VAD_PAD_FRAMES) * vad::FRAME;
    (start < samples_16k.len()).then_some(start)
}

/// Whether a recording holds speech at all, by the test finalize applies
/// before decoding. Tells an empty transcript of silence from one of speech.
pub fn contains_speech(samples: &[f32], native_rate: u32) -> bool {
    let at_16k = To16k::new(native_rate).and_then(|mut converter| {
        let mut converted = converter.push(samples)?;
        converted.extend(converter.finish()?);
        Ok(converted)
    });
    at_16k.is_ok_and(|samples| lead_speech_offset(&samples).is_some())
}

/// Middle of the last pause within the share of speech `committed` of `total`
/// words covers.
fn last_covered_pause(samples_16k: &[f32], committed: usize, total: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let speech = vad::speech_frames(samples_16k);
    let speech_frames = speech.iter().filter(|&&s| s).count();
    let covered = speech_frames * committed / (total * PAUSE_COVERAGE_DIVISOR);
    last_pause(&speech, |_, heard| heard <= covered)
}

/// Middle of the last [`PAUSE_FRAMES`]-long run of non-speech frames that
/// `fits` accepts, given that sample and the speech frames before it.
fn last_pause(speech: &[bool], fits: impl Fn(usize, usize) -> bool) -> Option<usize> {
    let mut heard = 0;
    let mut run = 0;
    let mut last = None;
    for (i, &is_speech) in speech.iter().enumerate() {
        if is_speech {
            heard += 1;
            run = 0;
            continue;
        }
        run += 1;
        let middle = (i + 1 - run + run / 2) * vad::FRAME;
        if run >= PAUSE_FRAMES && fits(middle, heard) {
            last = Some(middle);
        }
    }
    last
}

#[cfg(test)]
#[path = "../../../tests/unit/models/decode/local_agreement.rs"]
mod tests;
