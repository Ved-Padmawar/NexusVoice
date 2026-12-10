//! Who said what: the transcribed text of a meeting gets the speaker talking
//! when it starts, and runs of one speaker merge into segments.

use std::ops::Range;

use crate::data::rows::meeting::MeetingSegment;
use crate::models::diarizer::SpeakerTurn;
use crate::models::transcript::join_texts;
use crate::models::TimedSegment;

/// A stretch of transcribed text with its place in the meeting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// The pieces of one decoded chunk, which spans `chunk` of the meeting: a
/// piece per word where the model times words, else per segment, else the
/// chunk's text as one piece.
pub fn pieces(chunk: &Range<i64>, segments: &[TimedSegment]) -> Vec<Piece> {
    let length = chunk.end - chunk.start;
    let mut pieces = Vec::new();
    let mut push = |start: i64, end: i64, text: String| {
        if !text.trim().is_empty() {
            pieces.push(Piece {
                start_ms: chunk.start + start,
                end_ms: chunk.start + end,
                text,
            });
        }
    };
    let mut segment_start = 0;
    for segment in segments {
        let segment_end = segment
            .end_ms
            .unwrap_or(length)
            .clamp(segment_start, length);
        let spans: Option<Vec<(i64, i64)>> = segment
            .words
            .iter()
            .map(|word| Some((word.start_cs? * 10, word.end_cs? * 10)))
            .collect();
        if let Some(spans) = spans {
            for (word, (start, end)) in segment.words.iter().zip(spans) {
                push(start, end.max(start), word.text.clone());
            }
        } else {
            let text = join_texts(segment.words.iter().map(|word| word.text.as_str()));
            push(segment_start, segment_end, text);
        }
        segment_start = segment_end;
    }
    pieces
}

/// The speaker for each piece, then runs of one speaker merged. `turns` may
/// overlap and may be empty, which makes everything speaker 1.
pub fn segments(pieces: Vec<Piece>, turns: &[SpeakerTurn]) -> Vec<MeetingSegment> {
    let mut merged: Vec<(MeetingSegment, Vec<String>)> = Vec::new();
    for piece in pieces {
        let speaker = i64::from(speaker_of(&piece, turns));
        match merged.last_mut() {
            Some((segment, texts)) if segment.speaker == speaker => {
                segment.end_ms = piece.end_ms;
                texts.push(piece.text);
            }
            _ => merged.push((
                MeetingSegment {
                    speaker,
                    start_ms: piece.start_ms,
                    end_ms: piece.end_ms,
                    text: String::new(),
                },
                vec![piece.text],
            )),
        }
    }
    merged
        .into_iter()
        .map(|(mut segment, texts)| {
            segment.text = join_texts(texts.iter().map(String::as_str));
            segment
        })
        .collect()
}

/// The speaker talking when `piece` starts; between turns, the speaker of the
/// nearest one. Only the start counts: a word before a pause is timed to end
/// when the decoder emits its closing punctuation, which can be after the
/// next speaker has begun.
fn speaker_of(piece: &Piece, turns: &[SpeakerTurn]) -> u32 {
    let at = piece.start_ms;
    turns
        .iter()
        .min_by_key(|turn| (turn.start_ms - at).max(at - turn.end_ms).max(0))
        .map_or(1, |turn| turn.speaker)
}

#[cfg(test)]
#[path = "../../tests/unit/meetings/assign.rs"]
mod tests;
