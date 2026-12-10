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
            .map_or_else(
                || format!("Speaker {speaker}"),
                |named| one_line(&named.name),
            )
    }

    /// When a line was said: the time of day for a live meeting, with the date
    /// once it passes midnight, the offset into the file for an import.
    fn time(&self, start_ms: i64) -> String {
        match self.meeting.source {
            MeetingSource::Live => {
                let start = Local.from_utc_datetime(&self.meeting.created_at);
                let said = start + TimeDelta::milliseconds(start_ms);
                let format = if said.date_naive() == start.date_naive() {
                    "%-I:%M:%S %p"
                } else {
                    "%b %-d, %-I:%M:%S %p"
                };
                said.format(format).to_string()
            }
            MeetingSource::File => clock(start_ms),
        }
    }
}

/// Text on one line: a line break would end an SRT cue or a Markdown line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` on one line, with Markdown's punctuation made literal.
fn escape_markdown(text: &str) -> String {
    let mut out = String::new();
    for c in one_line(text).chars() {
        if "\\`*_[]<>#~|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Longest title kept in a file name, in chars, so the path stays well under
/// Windows' 260.
const MAX_STEM_CHARS: usize = 100;

/// Device names Windows refuses as a file name, whatever the extension.
const RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The file name for `meeting`: its title, with what a file name can't hold
/// replaced.
pub fn file_name(meeting: &Meeting, format: MeetingExportFormat) -> String {
    let stem: String = meeting
        .title
        .chars()
        .take(MAX_STEM_CHARS)
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces, which would change the name.
    let stem = stem.trim_start().trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { "Meeting" } else { stem };
    let device = stem.split('.').next().unwrap_or_default().trim_end();
    let reserved = RESERVED_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(device));
    let prefix = if reserved { "_" } else { "" };
    format!("{prefix}{stem}.{}", format.extension())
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
    let mut out = format!(
        "# {}\n\n{}\n",
        escape_markdown(&notes.meeting.title),
        heading(notes.meeting)
    );
    if let Some(summary) = &notes.meeting.summary {
        // The notes carry their own `## Summary` and `## Action items` headings.
        let _ = write!(out, "\n{}\n", summary.trim());
    }
    out += "\n## Transcript\n";
    for segment in notes.segments {
        let _ = write!(
            out,
            "\n**{}** \u{b7} {}\\\n{}\n",
            escape_markdown(&notes.speaker(segment.speaker)),
            notes.time(segment.start_ms),
            one_line(&segment.text)
        );
    }
    out
}

fn text(notes: &Notes) -> String {
    let mut out = format!("{}\n{}\n", notes.meeting.title, heading(notes.meeting));
    if let Some(summary) = &notes.meeting.summary {
        out.push('\n');
        for line in summary.trim().lines() {
            match line.strip_prefix("## ") {
                Some(heading) => out.push_str(&heading.to_uppercase()),
                None => out.push_str(line),
            }
            out.push('\n');
        }
    }
    out += "\nTRANSCRIPT\n";
    for segment in notes.segments {
        let _ = write!(
            out,
            "\n{} ({})\n{}\n",
            notes.speaker(segment.speaker),
            notes.time(segment.start_ms),
            one_line(&segment.text)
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
                one_line(&segment.text)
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
