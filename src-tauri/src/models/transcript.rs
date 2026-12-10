//! Structured transcription output: the words and segments of a single decode.

/// One decoded word. Subword BPE fragments are merged into whole words upstream.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    /// Start and end timestamps in centiseconds, `None` when the model reports
    /// no per-word timing.
    pub start_cs: Option<i64>,
    pub end_cs: Option<i64>,
}

/// One decoded segment: its cleaned words plus where it ends on the decode's
/// audio timeline. The end time is what lets the streaming pipeline trim the
/// audio window at a segment boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedSegment {
    pub words: Vec<Word>,
    /// Segment end relative to the start of the decoded audio, in milliseconds.
    /// `None` when the model reports no timestamps at all.
    pub end_ms: Option<i64>,
}

/// Chinese and Japanese text, with its punctuation, is written without spaces.
fn is_spaceless(c: char) -> bool {
    matches!(
        c,
        '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}'
    )
}

/// Join words into a transcript, attaching trailing punctuation to its word and
/// leaving no space between two spaceless-script characters.
pub fn join_words<'a>(words: impl IntoIterator<Item = &'a Word>) -> String {
    join_texts(words.into_iter().map(|w| w.text.as_str()))
}

/// [`join_words`] for the words' text alone.
pub fn join_texts<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for text in texts {
        let t = text.trim();
        let Some(first) = t.chars().next() else {
            continue;
        };
        // Punctuation attaches to the previous word rather than taking a space.
        let attaches = matches!(first, ',' | '.' | '!' | '?' | ';' | ':' | '\'')
            || out
                .chars()
                .next_back()
                .is_some_and(|last| is_spaceless(last) && is_spaceless(first));
        if !out.is_empty() && !attaches {
            out.push(' ');
        }
        out.push_str(t);
    }
    out
}

/// Strip the dash whisper prepends to short utterances, rendering them as
/// dialogue ("- Hello."). Leading run only: an interior dash is real
/// punctuation, and an all-dash transcript is hallucination, so empty is right.
#[must_use]
pub fn strip_leading_dashes(text: &str) -> &str {
    text.trim_start_matches(|c: char| matches!(c, '-' | '–' | '—') || c.is_whitespace())
}

#[cfg(test)]
#[path = "../../tests/unit/models/transcript.rs"]
mod tests;
