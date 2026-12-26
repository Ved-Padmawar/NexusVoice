//! Decode path for single-shot models: a growing window confirmed with
//! `LocalAgreement-2`.
//!
//! The active window is re-decoded whenever [`MIN_NEW_AUDIO_SECS`] of new audio
//! arrives; re-decoding the same audio is what lets a later pass revise an
//! earlier guess.
//!
//! Committing and trimming are separate. Words are committed once two
//! consecutive hypotheses agree on them, and reworded by later decodes that
//! still cover them: a word at the very end of the audio is often a guess.
//! Trimming only drops audio already behind the committed text, so a trim that
//! finds no cut point costs compute, never text.
//!
//! Based on ÚFAL's `whisper_streaming` (<https://github.com/ufal/whisper_streaming>;
//! Macháček et al., 2023).

use crate::engine::CancelMark;
use crate::models::preprocess::To16k;
use crate::models::transcript::{join_words, Word};
use crate::models::vad;
use crate::models::{Decoded, Hints, Pass, TimedSegment, TranscriptionEngine};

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
/// Letters a decode may change in the committed text it covers: a wrong last
/// word or a respelling. One that changes more often skipped speech.
const MAX_LETTERS_REWORDED: usize = 8;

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
    /// Words confirmed by LocalAgreement-2, in order.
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
    /// Leading hypothesis words that are the last committed ones.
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
    /// [`Self::fed`] on. Decodes synchronously — call from a blocking thread.
    pub fn poll(
        &mut self,
        new_audio: &[f32],
        native_rate: u32,
        engine: &TranscriptionEngine,
        mark: CancelMark,
        hints: &Hints,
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
        let segments =
            match engine.transcribe_segments(mark, &leveled, &prompt, Pass::Provisional, hints) {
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

        self.absorb(segments);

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

    /// Take `segments` as the hypothesis: reword the committed text it covers,
    /// then commit what it and the last one agree on.
    fn absorb(&mut self, segments: Vec<TimedSegment>) {
        let hyp: Vec<&Word> = segments.iter().flat_map(|s| &s.words).collect();
        let norm: Vec<String> = hyp.iter().map(|w| normalize_word(&w.text)).collect();
        let seam = self.seam(&norm);
        // It holds nothing past the committed text it lost: the last one stands.
        if seam.skipped > 0 && seam.skipped == norm.len() {
            return;
        }
        let agreed = common_prefix_len(&self.prev_norm, &norm[seam.restated..]);
        let settled = seam.restated + agreed;
        self.committed.truncate(seam.kept);
        self.committed_norm.truncate(seam.kept);
        for (word, n) in hyp.iter().zip(&norm).take(settled).skip(seam.skipped) {
            self.committed.push((*word).clone());
            self.committed_norm.push(n.clone());
        }
        self.prev_norm = norm[settled..].to_vec();
        self.hyp_committed = settled;
        self.pause_cut = false;
        self.segments = segments;
    }

    fn seam(&self, hypothesis: &[String]) -> Seam {
        if self.pause_cut {
            return trailing_overlap(&self.committed_norm, hypothesis);
        }
        let all = self.committed_norm.len();
        let covered = &self.committed_norm[all - self.hyp_committed..];
        let before = all - covered.len();
        let (kept, skipped, restated) = match restated_words(covered, hypothesis) {
            Some((n, edits)) if edits <= MAX_LETTERS_REWORDED => (before, 0, n),
            Some((n, _)) => (all, n, n),
            None if hypothesis.len() < covered.len() => (all, hypothesis.len(), hypothesis.len()),
            // Other words altogether: a better reading while no audio was cut,
            // else new speech, as the cut took the committed words.
            None if before == 0 => (0, 0, 0),
            None => (all, 0, 0),
        };
        Seam {
            kept,
            skipped,
            restated,
        }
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
                start_cs: None,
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

    /// Cut at the last pause between committed words, dropping those that start
    /// before it. Parakeet stretches a word's end over the pause after it.
    fn trim_at_timed_pause(&mut self, native_rate: u32) -> bool {
        let Some(starts) = self
            .segments
            .iter()
            .flat_map(|s| &s.words)
            .map(|w| w.start_cs)
            .collect::<Option<Vec<i64>>>()
        else {
            return false;
        };
        let dropped = |cut: usize| {
            starts
                .iter()
                .take_while(|&&start| from_ms(start * 10, 16_000) < cut)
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
    /// and [`Self::absorb`] finds which committed words are restated. The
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
    /// text, rewording the committed words it covers. `Err` means the audio
    /// could not be prepared, so the tail was never decoded.
    fn finish(
        mut self,
        new_audio: &[f32],
        native_rate: u32,
        engine: &TranscriptionEngine,
        hints: &Hints,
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
            hints,
        ) {
            Ok(Decoded {
                segments,
                truncated,
            }) => {
                let hyp: Vec<Word> = segments.into_iter().flat_map(|s| s.words).collect();
                let norm: Vec<String> = hyp.iter().map(|w| normalize_word(&w.text)).collect();
                let seam = self.seam(&norm);
                if seam.skipped < hyp.len() {
                    self.committed.truncate(seam.kept);
                    self.committed.extend(hyp.into_iter().skip(seam.skipped));
                } else {
                    // As in `poll`: without the speech, the last hypothesis stands.
                    let pending = self.segments.iter().flat_map(|s| &s.words);
                    self.committed
                        .extend(pending.skip(self.hyp_committed).cloned());
                }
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

/// Finalize a recording: decode the audio the session hasn't committed yet and
/// return the transcript. No session decodes the whole buffer in one pass. `Err`
/// means the audio could not be prepared.
pub fn finalize(
    session: Option<LocalAgreementSession>,
    buffer: &[f32],
    native_rate: u32,
    engine: &TranscriptionEngine,
    hints: &Hints,
) -> Result<FinalText, String> {
    let session = session.unwrap_or_default();
    let start = session.fed().min(buffer.len());
    session.finish(&buffer[start..], native_rate, engine, hints)
}

/// Where a hypothesis takes over from the committed text.
#[derive(Debug, PartialEq, Eq)]
struct Seam {
    /// Committed words that stay.
    kept: usize,
    /// Leading hypothesis words left out, as the committed ones they restate stay.
    skipped: usize,
    /// Leading hypothesis words that restate committed ones.
    restated: usize,
}

/// How many leading words of `hypothesis` restate `covered`, the committed words
/// in its audio, and in how many letters they differ. `None` when none do.
/// Compared by letters: a re-decode may split a word ("seagoing" → "sea going").
/// Of equally close runs the shortest, so a real word is never taken for a guess
/// it replaced.
fn restated_words(covered: &[String], hypothesis: &[String]) -> Option<(usize, usize)> {
    let letters: Vec<char> = covered.iter().flat_map(|w| w.chars()).collect();
    let heard: Vec<char> = hypothesis.iter().flat_map(|w| w.chars()).collect();
    let edits = edits_to_prefixes(letters.iter(), heard.iter());
    let ends = hypothesis.iter().scan(0, |end, word| {
        *end += word.chars().count();
        Some(*end)
    });
    std::iter::once(0)
        .chain(ends)
        .enumerate()
        // Punctuation on its own has no letters: it goes with the word before.
        .min_by_key(|&(words, end)| (edits[end], end, std::cmp::Reverse(words)))
        .map(|(words, end)| (words, edits[end]))
        .filter(|&(_, edits)| edits * 2 <= letters.len())
}

/// The seam when it is unknown how much committed text the window covers: the
/// longest run of leading `hypothesis` words that restates a tail of
/// `committed`, each reworded word ("misses" → "Mrs.") costing it
/// [`OVERLAP_WORDS_PER_EDIT`].
fn trailing_overlap(committed: &[String], hypothesis: &[String]) -> Seam {
    let (tail, restated) = (1..=hypothesis.len())
        .filter_map(|end| {
            let (tail, edits) = closest_tail(committed, &hypothesis[..end])?;
            Some((
                end.saturating_sub(edits * OVERLAP_WORDS_PER_EDIT),
                end,
                tail,
            ))
        })
        .max()
        .map_or((0, 0), |(_, end, tail)| (tail, end));
    Seam {
        kept: committed.len() - tail,
        skipped: 0,
        restated,
    }
}

/// The tail of `committed` fewest word edits from `run`, as its length and
/// those edits, `None` over the allowance.
fn closest_tail(committed: &[String], run: &[String]) -> Option<(usize, usize)> {
    let longest = (run.len() + run.len() / OVERLAP_WORDS_PER_EDIT).min(committed.len());
    // Back to front, so one pass covers every tail length.
    edits_to_prefixes(run.iter().rev(), committed.iter().rev().take(longest))
        .into_iter()
        .enumerate()
        .skip(1)
        .filter(|&(tail, edits)| edits * OVERLAP_WORDS_PER_EDIT <= tail.max(run.len()))
        .min_by_key(|&(tail, edits)| (edits, tail.abs_diff(run.len())))
}

/// Edits between all of `items` and each prefix of `other`, by its length.
fn edits_to_prefixes<'a, T: PartialEq + 'a>(
    items: impl Iterator<Item = &'a T>,
    other: impl Iterator<Item = &'a T>,
) -> Vec<usize> {
    let other: Vec<&T> = other.collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for item in items {
        let mut diagonal = row[0];
        row[0] += 1;
        for (k, other_item) in other.iter().enumerate() {
            let substitute = diagonal + usize::from(*other_item != item);
            diagonal = row[k + 1];
            row[k + 1] = substitute.min(row[k] + 1).min(diagonal + 1);
        }
    }
    row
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
                self.found = Some(start.saturating_sub(vad::KEEP_BEFORE * vad::FRAME));
                self.detector = None;
                break;
            }
        }
        self.found
    }
}

/// First sample of confident speech in a 16 kHz buffer, padded back by
/// [`vad::KEEP_BEFORE`].
///
/// Only the lead-in is ever trimmed — marking the *end* of speech this way
/// silently truncates real dictation. Interior pauses are left alone.
fn lead_speech_offset(samples_16k: &[f32]) -> Option<usize> {
    // A trailing partial frame is ignored; at 16 ms it is below our padding.
    let first = vad::speech_frames(samples_16k).iter().position(|&s| s)?;

    let start = first.saturating_sub(vad::KEEP_BEFORE) * vad::FRAME;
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
