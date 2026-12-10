//! A meeting's notes as a file: its summary and transcript as Markdown or
//! plain text, or its lines as subtitles.

use std::fmt::Write;

use chrono::{Local, TimeDelta, TimeZone};
use serde::Deserialize;

use crate::data::rows::meeting::{Meeting, MeetingSegment, MeetingSource, SpeakerName};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum MeetingExportFormat {
    Md,
    Txt,
    Srt,
}

impl MeetingExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Md => "md",
            Self::Txt => "txt",
            Self::Srt => "srt",
        }
    }
}

/// What an export holds.
pub struct Notes<'a> {
    pub meeting: &'a Meeting,
    pub segments: &'a [MeetingSegment],
    pub speakers: &'a [SpeakerName],
}

impl Notes<'_> {
    fn speaker(&self, speaker: i64) -> String {
        self.speakers
            .iter()
            .find(|named| named.speaker == speaker)
            .map_or_else(|| format!("Speaker {speaker}"), |named| named.name.clone())
    }

    /// When a line was said: the time of day for a live meeting, the offset
    /// into the file for an import, as the window shows it.
    fn time(&self, start_ms: i64) -> String {
        match self.meeting.source {
            MeetingSource::Live => {
                let start = Local.from_utc_datetime(&self.meeting.created_at);
                (start + TimeDelta::milliseconds(start_ms))
                    .format("%-I:%M:%S %p")
                    .to_string()
            }
            MeetingSource::File => clock(start_ms),
        }
    }
}

/// The file name for `meeting`: its title, with what a file name can't hold
/// replaced.
pub fn file_name(meeting: &Meeting, format: MeetingExportFormat) -> String {
    let stem: String = meeting
        .title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces, which would change the name.
    let stem = stem.trim().trim_end_matches('.');
    let stem = if stem.is_empty() { "Meeting" } else { stem };
    format!("{stem}.{}", format.extension())
}

pub fn render(notes: &Notes, format: MeetingExportFormat) -> String {
    match format {
        MeetingExportFormat::Md => markdown(notes),
        MeetingExportFormat::Txt => text(notes),
        MeetingExportFormat::Srt => subtitles(notes),
    }
}

/// "Dec 10, 2026, 8:30 PM · 5:19"
fn heading(meeting: &Meeting) -> String {
    let start = Local.from_utc_datetime(&meeting.created_at);
    format!(
        "{} \u{b7} {}",
        start.format("%b %-d, %Y, %-I:%M %p"),
        clock(meeting.duration_ms)
    )
}

// Writing to a String can't fail.
fn markdown(notes: &Notes) -> String {
    let mut out = format!("# {}\n\n{}\n", notes.meeting.title, heading(notes.meeting));
    if let Some(summary) = &notes.meeting.summary {
        let _ = write!(out, "\n## Summary\n\n{}\n", summary.trim());
    }
    out += "\n## Transcript\n";
    for segment in notes.segments {
        let _ = write!(
            out,
            "\n**{}** \u{b7} {}\\\n{}\n",
            notes.speaker(segment.speaker),
            notes.time(segment.start_ms),
            segment.text
        );
    }
    out
}

fn text(notes: &Notes) -> String {
    let mut out = format!("{}\n{}\n", notes.meeting.title, heading(notes.meeting));
    if let Some(summary) = &notes.meeting.summary {
        let _ = write!(out, "\nSUMMARY\n\n{}\n", summary.trim());
    }
    out += "\nTRANSCRIPT\n";
    for segment in notes.segments {
        let _ = write!(
            out,
            "\n{} ({})\n{}\n",
            notes.speaker(segment.speaker),
            notes.time(segment.start_ms),
            segment.text
        );
    }
    out
}

/// `SubRip` (.srt): numbered cues of `HH:MM:SS,mmm --> HH:MM:SS,mmm`, offsets from the
/// start of the audio whatever its source.
fn subtitles(notes: &Notes) -> String {
    let cue = |ms: i64| {
        let ms = ms.max(0);
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    notes
        .segments
        .iter()
        .enumerate()
        .map(|(i, segment)| {
            format!(
                "{}\n{} --> {}\n{}: {}\n",
                i + 1,
                cue(segment.start_ms),
                cue(segment.end_ms.max(segment.start_ms)),
                notes.speaker(segment.speaker),
                segment.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `5:19`, or `1:02:03` past an hour.
fn clock(ms: i64) -> String {
    // Rounded, as the window shows it.
    let seconds = (ms.max(0) + 500) / 1000;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
#[path = "../../tests/unit/meetings/export.rs"]
mod tests;
