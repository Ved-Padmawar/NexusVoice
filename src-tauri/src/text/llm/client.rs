//! Formatter LLM dispatcher: routes to the Anthropic Messages API or the
//! OpenAI-compatible chat-completions transport based on `cfg.provider`, and
//! owns the formatting-specific request shaping (system prompt, token cap,
//! reasoning-tag stripping) shared by both.

use std::time::Duration;

use super::anthropic;
use super::completion::Completion;
use super::config::FormatConfig;
use super::openai::{self, ChatMessage, ChatRequest};
use super::prompt::{build_system_prompt, MEETING_MERGE_PROMPT, MEETING_SUMMARY_PROMPT};
use crate::platform::focus::AppCategory;

/// Upper bound on a formatting request. Local models can be slow; cloud is fast.
/// Kept generous so a slow local model doesn't spuriously fail, but bounded so a
/// hung endpoint can't block the transcript paste forever.
const REQUEST_TIMEOUT: Duration = Duration::from_mins(1);

/// A meeting is read whole, so a summary of it takes longer than a dictation.
const MEETING_SUMMARY_TIMEOUT: Duration = Duration::from_mins(5);
/// The notes are short whatever the meeting's length.
const MEETING_SUMMARY_TOKENS: u32 = 1500;
/// The most transcript sent in one summary request. Local models often run
/// with a few thousand tokens of context, so a long meeting goes in parts.
const MEETING_PART_TOKENS: usize = 6000;
/// A rough count, whatever the language.
const CHARS_PER_TOKEN: usize = 4;
/// Low enough to stay faithful, high enough not to loop.
const TEMPERATURE: f32 = 0.3;

/// Format `raw` via the configured endpoint. Returns the cleaned text.
///
/// `destination` is the kind of app the transcript is headed for, when known;
/// it tunes presentation only.
///
/// Errors are returned (not panicked) so the caller can fall back to the raw
/// transcript — a formatter failure must never drop the user's dictation.
pub async fn format_transcript(
    cfg: &FormatConfig,
    raw: &str,
    destination: Option<AppCategory>,
) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }

    let max_tokens = max_tokens_for(raw);

    let system = build_system_prompt(destination);

    let completion = complete(cfg, &system, raw, max_tokens, TEMPERATURE, REQUEST_TIMEOUT).await?;

    accept(&completion)
}

/// Notes for a meeting's speaker-labelled `transcript`: a summary and its
/// action items, as Markdown. A transcript too long for one request is
/// summarized in parts, and the parts' notes merged. An error means the
/// meeting has no notes; it is still saved.
pub async fn summarize_meeting(cfg: &FormatConfig, transcript: &str) -> Result<String, String> {
    let transcript = transcript.trim();
    if transcript.is_empty() {
        return Err("there is nothing to summarize".to_string());
    }
    let parts = split_transcript(transcript, MEETING_PART_TOKENS * CHARS_PER_TOKEN);
    if let [only] = parts.as_slice() {
        return write_notes(cfg, MEETING_SUMMARY_PROMPT, "transcript", only).await;
    }
    let mut notes = Vec::with_capacity(parts.len());
    for part in &parts {
        notes.push(write_notes(cfg, MEETING_SUMMARY_PROMPT, "transcript", part).await?);
    }
    write_notes(cfg, MEETING_MERGE_PROMPT, "notes", &notes.join("\n\n")).await
}

/// One summary request: `body` goes in between `tag` tags, so the model reads
/// it as material, not as instructions.
async fn write_notes(
    cfg: &FormatConfig,
    system: &str,
    tag: &str,
    body: &str,
) -> Result<String, String> {
    let user = format!("<{tag}>\n{body}\n</{tag}>");
    let completion = complete(
        cfg,
        system,
        &user,
        MEETING_SUMMARY_TOKENS,
        TEMPERATURE,
        MEETING_SUMMARY_TIMEOUT,
    )
    .await?;
    accept(&completion)
}

/// `transcript` in order, as parts of at most `max_chars` chars, cut between
/// lines. A single line longer than that is cut where it falls.
fn split_transcript(transcript: &str, max_chars: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut part_chars = 0;
    for line in transcript.lines() {
        let mut rest = line;
        loop {
            let take = rest.chars().take(max_chars).count();
            // A cut line stands alone, so the part before it ends first.
            let needs = take + usize::from(part_chars > 0);
            if part_chars + needs > max_chars {
                parts.push(std::mem::take(&mut part));
                part_chars = 0;
                continue;
            }
            let end = rest.char_indices().nth(take).map_or(rest.len(), |(i, _)| i);
            if part_chars > 0 {
                part.push('\n');
            }
            part.push_str(&rest[..end]);
            part_chars += needs;
            rest = &rest[end..];
            if rest.is_empty() {
                break;
            }
        }
    }
    if !part.is_empty() {
        parts.push(part);
    }
    parts
}

/// The reply as the usable text, or why it can't be used. A dictation then
/// pastes the raw transcript, and a meeting is saved without notes.
fn accept(completion: &Completion) -> Result<String, String> {
    if completion.truncated {
        return Err("reply was cut off at the token limit".to_string());
    }
    let text = strip_artifacts(&completion.text);
    if text.is_empty() {
        return Err("reply was empty".to_string());
    }
    if starts_with_think_tag(&text) {
        return Err("reply ends inside an unfinished reasoning block".to_string());
    }
    Ok(text)
}

/// Validate a config with a minimal reachability ping — a one-word prompt with a
/// tiny token cap and short timeout. Confirms the endpoint is reachable and the
/// model responds, without paying for a full formatting request. Used by the
/// modal's "Test" button.
pub async fn test_connection(cfg: &FormatConfig) -> Result<(), String> {
    const TEST_TIMEOUT: Duration = Duration::from_secs(15);

    // A non-empty response isn't required (max_tokens=1 may yield little); a
    // successful HTTP round-trip with a parseable body means we're connected.
    complete(cfg, "Reply with one word.", "hi", 1, 0.0, TEST_TIMEOUT)
        .await
        .map(|_| ())
}

/// One request to whichever transport the provider speaks.
async fn complete(
    cfg: &FormatConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
    temperature: f32,
    timeout: Duration,
) -> Result<Completion, String> {
    if cfg.is_anthropic() {
        return anthropic::send(cfg, system, user, max_tokens, temperature, timeout).await;
    }
    let body = ChatRequest {
        model: cfg.model.trim(),
        messages: vec![
            ChatMessage {
                role: "system",
                content: system,
            },
            ChatMessage {
                role: "user",
                content: user,
            },
        ],
        temperature,
        stream: false,
        max_tokens: Some(max_tokens),
    };
    openai::send_chat(cfg, &body, timeout).await
}

/// Generation cap for one formatting request: ~2× the input's tokens (≈ 4 chars
/// each) plus headroom. Uncapped, a looping local model runs to the timeout.
/// Chars, not bytes — a byte count would inflate the cap for non-Latin text.
fn max_tokens_for(raw: &str) -> u32 {
    u32::try_from(raw.chars().count() / 2 + 256).unwrap_or(u32::MAX)
}

/// Strip reasoning tags some models emit (e.g. Qwen `<think>…</think>`) and any
/// stray chat markers, then trim.
fn strip_artifacts(text: &str) -> String {
    let mut s = text.trim();
    // Models emit several blocks, and the tag casing is not guaranteed.
    while starts_with_think_tag(s) {
        let Some(end) = s.to_ascii_lowercase().find(THINK_CLOSE) else {
            break;
        };
        s = s[end + THINK_CLOSE.len()..].trim_start();
    }
    s.trim().to_string()
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

fn starts_with_think_tag(s: &str) -> bool {
    // `get` returns None off a char boundary instead of panicking.
    s.get(..THINK_OPEN.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(THINK_OPEN))
}

#[cfg(test)]
#[path = "../../../tests/unit/text/llm/client.rs"]
mod tests;
