use chrono::NaiveDateTime;

use super::{file_name, render, MeetingExportFormat, Notes};
use crate::data::rows::meeting::{
    Meeting, MeetingSegment, MeetingSource, MeetingStatus, SpeakerName,
};

fn meeting(title: &str) -> Meeting {
    Meeting {
        id: 1,
        title: title.to_string(),
        created_at: NaiveDateTime::parse_from_str("2026-12-10 14:30:00", "%Y-%m-%d %H:%M:%S")
            .unwrap(),
        duration_ms: 3_725_000,
        source: MeetingSource::File,
        status: MeetingStatus::Done,
        audio_file: None,
        summary: None,
        error: None,
    }
}

#[test]
fn subtitles_time_each_line_and_name_its_speaker() {
    let meeting = meeting("Sync");
    let segments = [
        MeetingSegment {
            speaker: 1,
            start_ms: 1_250,
            end_ms: 4_000,
            text: "Hi.".to_string(),
        },
        // Past an hour, and an end the decoder put before the start.
        MeetingSegment {
            speaker: 2,
            start_ms: 3_661_005,
            end_ms: 3_661_000,
            text: "Bye.".to_string(),
        },
    ];
    let speakers = [SpeakerName {
        speaker: 1,
        name: "Ana".to_string(),
    }];
    let notes = Notes {
        meeting: &meeting,
        segments: &segments,
        speakers: &speakers,
    };

    assert_eq!(
        render(&notes, MeetingExportFormat::Srt),
        "1\n00:00:01,250 --> 00:00:04,000\nAna: Hi.\n\n2\n01:01:01,005 --> 01:01:01,005\nSpeaker 2: Bye.\n"
    );
}

#[test]
fn a_title_becomes_a_name_windows_can_save() {
    let cases = [
        ("Q4: plan / review?", "Q4- plan - review-.md"),
        ("Notes...  ", "Notes.md"),
        ("  ", "Meeting.md"),
    ];
    for (title, expected) in cases {
        assert_eq!(
            file_name(&meeting(title), MeetingExportFormat::Md),
            expected,
            "{title:?}"
        );
    }
}
