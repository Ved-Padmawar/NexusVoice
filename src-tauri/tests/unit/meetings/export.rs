use chrono::{Local, NaiveDateTime, TimeDelta, TimeZone};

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
            text: "Bye.\n\nSee you.".to_string(),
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
        "1\n00:00:01,250 --> 00:00:04,000\nAna: Hi.\n\n2\n01:01:01,005 --> 01:01:01,005\nSpeaker 2: Bye. See you.\n"
    );
}

#[test]
fn markdown_in_a_title_or_speaker_name_stays_literal() {
    let meeting = meeting("Q4 *plan* [draft]");
    let segments = [MeetingSegment {
        speaker: 1,
        start_ms: 0,
        end_ms: 500,
        text: "One\nTwo".to_string(),
    }];
    let speakers = [SpeakerName {
        speaker: 1,
        name: "a_b `c`".to_string(),
    }];
    let md = render(
        &Notes {
            meeting: &meeting,
            segments: &segments,
            speakers: &speakers,
        },
        MeetingExportFormat::Md,
    );

    assert!(md.starts_with("# Q4 \\*plan\\* \\[draft\\]\n"));
    assert!(md.contains("**a\\_b \\`c\\`** \u{b7} 0:00\\\nOne Two\n"));
}

#[test]
fn a_live_line_past_midnight_carries_its_date() {
    let mut meeting = meeting("Late");
    meeting.source = MeetingSource::Live;
    let line = |start_ms| MeetingSegment {
        speaker: 1,
        start_ms,
        end_ms: start_ms + 500,
        text: "Hi.".to_string(),
    };
    let segments = [line(0), line(86_400_000)];
    let txt = render(
        &Notes {
            meeting: &meeting,
            segments: &segments,
            speakers: &[],
        },
        MeetingExportFormat::Txt,
    );

    let next_day = Local.from_utc_datetime(&meeting.created_at) + TimeDelta::days(1);
    let lines: Vec<&str> = txt.lines().filter(|l| l.starts_with("Speaker 1")).collect();
    assert!(!lines[0].contains(','));
    assert!(lines[1].contains(&next_day.format("%b %-d,").to_string()));
}

#[test]
fn a_title_becomes_a_name_windows_can_save() {
    let cases = [
        ("Q4: plan / review?", "Q4- plan - review-.md"),
        ("Notes...  ", "Notes.md"),
        ("  ", "Meeting.md"),
        ("Notes. . ", "Notes.md"),
        ("con", "_con.md"),
        ("Aux.report", "_Aux.report.md"),
        ("lpt9 ", "_lpt9.md"),
        ("Console", "Console.md"),
    ];
    for (title, expected) in cases {
        assert_eq!(
            file_name(&meeting(title), MeetingExportFormat::Md),
            expected,
            "{title:?}"
        );
    }

    let long = file_name(&meeting(&"é".repeat(300)), MeetingExportFormat::Txt);
    assert_eq!(long, format!("{}.txt", "é".repeat(100)));
}

#[test]
fn the_summary_appears_once_under_its_own_headings() {
    let mut meeting = meeting("Sync");
    meeting.summary = Some("## Summary\nWe met.\n\n## Action items\n- Ana: ship.\n".to_string());
    let notes = Notes {
        meeting: &meeting,
        segments: &[],
        speakers: &[],
    };

    let md = render(&notes, MeetingExportFormat::Md);
    assert_eq!(md.matches("Summary").count(), 1);
    assert!(md.contains("\n## Action items\n- Ana: ship.\n"));

    let txt = render(&notes, MeetingExportFormat::Txt);
    assert!(txt.contains("\nSUMMARY\nWe met.\n\nACTION ITEMS\n- Ana: ship.\n"));
    assert!(!txt.contains("##"));
}
