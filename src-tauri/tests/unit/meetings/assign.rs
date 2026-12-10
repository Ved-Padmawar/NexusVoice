use super::*;
use crate::models::transcript::Word;

fn word(text: &str, span_cs: Option<(i64, i64)>) -> Word {
    Word {
        text: text.to_string(),
        start_cs: span_cs.map(|(start, _)| start),
        end_cs: span_cs.map(|(_, end)| end),
    }
}

fn turn(speaker: u32, start_ms: i64, end_ms: i64) -> SpeakerTurn {
    SpeakerTurn {
        speaker,
        start_ms,
        end_ms,
    }
}

fn piece(text: &str, start_ms: i64, end_ms: i64) -> Piece {
    Piece {
        start_ms,
        end_ms,
        text: text.to_string(),
    }
}

#[test]
fn words_go_to_the_speaker_talking_when_they_start_and_runs_merge() {
    // Turns as the diarizer reported them for a real two-voice recording.
    let turns = [
        turn(1, 2_150, 4_770),
        turn(2, 6_270, 11_140),
        turn(1, 12_630, 15_030),
    ];
    let pieces = vec![
        piece("next", 4_400, 4_480),
        // Its end runs over the pause into speaker 2's turn; it is still speaker 1's.
        piece("week.", 4_560, 6_640),
        piece("Thanks.", 6_720, 7_000),
        // In the pause after a turn: the nearest turn is speaker 2's.
        piece("review.", 11_200, 12_700),
        // Past every turn: the nearest is speaker 1's last.
        piece("Bye.", 16_000, 16_500),
    ];

    let segments = segments(pieces, &turns);

    let lines: Vec<_> = segments
        .iter()
        .map(|s| (s.speaker, s.start_ms, s.end_ms, s.text.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            (1, 4_400, 6_640, "next week."),
            (2, 6_720, 12_700, "Thanks. review."),
            (1, 16_000, 16_500, "Bye."),
        ]
    );
}

#[test]
fn a_chunks_pieces_are_timed_by_word_then_segment_and_offset_into_the_meeting() {
    let chunk = 20_000..40_000;
    let timed = TimedSegment {
        // A pause before "morning.": its start is its own, not where "Good" ended.
        words: vec![
            word("Good", Some((0, 40))),
            word("morning.", Some((60, 90))),
        ],
        end_ms: Some(900),
    };
    let untimed = TimedSegment {
        words: vec![word("Next", None), word("topic.", None)],
        end_ms: Some(3_000),
    };

    let pieces = pieces(&chunk, &[timed, untimed]);

    assert_eq!(
        pieces,
        [
            piece("Good", 20_000, 20_400),
            piece("morning.", 20_600, 20_900),
            piece("Next topic.", 20_900, 23_000),
        ]
    );
}
