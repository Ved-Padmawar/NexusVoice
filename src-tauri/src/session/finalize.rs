//! Turn a finished recording into delivered text: decode the tail, clean it
//! up, optionally format it, apply the dictionary, save it, paste it.
//!
//! Runs as a background task the webviews have no part in, so reloading or
//! closing a window cannot drop a dictation.

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::bridge::events::{TranscriptionComplete, TranscriptionError, TranscriptionWarning};
use crate::data::dto::transcript::CreateTranscript;
use crate::data::repositories::transcript::TranscriptRepository;
use crate::data::Database;
use crate::models::cache::{EngineCache, EngineLease, SharedEngine};
use crate::models::catalog::ModelEntry;
use crate::models::decode::{contains_speech, FinalText, LocalAgreementSession, Streamed};
use crate::models::preprocess::to_16k;
use crate::models::transcript::strip_leading_dashes;
use crate::models::TranscriptionEngine;
use crate::platform::focus::{foreground_app, FocusTarget};
use crate::server::dictation::{Answer, Transcript};
use crate::server::Server;
use crate::settings::Settings;
use crate::text::dictionary::Dictionary;
use crate::text::remove_fillers;

/// What the microphone heard.
#[derive(Clone)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub duration_seconds: Option<f64>,
}

/// Where the words come from, with what was decoded while the user spoke.
pub enum Source {
    Local {
        engine: SharedEngine,
        /// Holds the model until the decode is done.
        lease: EngineLease,
        /// Local-agreement state; `None` decodes the whole buffer in one pass.
        session: Option<Box<LocalAgreementSession>>,
        /// Transcript from the native stream; `None` decodes from `session`.
        streamed: Option<Streamed>,
    },
    Server {
        /// `None` sends the whole recording again.
        answer: Option<Answer>,
        model: &'static ModelEntry,
    },
}

/// Everything finalize needs, taken from the recorder when capture stops.
pub struct Recording {
    pub source: Source,
    /// The saved language when the recording started.
    pub language: Option<String>,
    pub audio: Audio,
    /// App that had focus when recording started: shapes the formatter's output.
    pub focus: Option<FocusTarget>,
}

pub async fn run(app: &AppHandle, recording: Recording) {
    let Recording {
        source,
        language,
        audio,
        focus,
    } = recording;

    // Kept apart from the decode, which consumes the samples.
    let kept_audio = app
        .state::<Settings>()
        .saved_audio()
        .enabled
        .then(|| audio.clone());
    let duration_seconds = audio.duration_seconds;
    let (model, decoded) = match source {
        Source::Local {
            engine,
            lease,
            session,
            streamed,
        } => {
            let model = engine.entry.id.clone();
            let decoded = decode(engine, session.map(|s| *s), streamed, audio, language).await;
            // A long dictation is use too: the idle clock starts when it ends.
            app.state::<EngineCache>().touch();
            drop(lease);
            (model, decoded)
        }
        Source::Server { answer, model } => (
            model.id.clone(),
            decode_on_server(app, answer, audio, language).await,
        ),
    };

    let Decoded {
        text,
        complete,
        heard_speech,
    } = match decoded {
        Ok(decoded) => decoded,
        Err(message) => {
            let kept = keep_if_saving(app, kept_audio, focus).await;
            let message = if kept { KEPT } else { message };
            let _ = TranscriptionError(message.to_string()).emit(app);
            return;
        }
    };
    if !complete && !text.is_empty() {
        let _ = TranscriptionWarning(
            "Part of your dictation could not be transcribed, so the end may be missing."
                .to_string(),
        )
        .emit(app);
    }
    if text.is_empty() {
        if heard_speech {
            log::info!("speech was heard but nothing could be transcribed");
            let kept = keep_if_saving(app, kept_audio, focus).await;
            let message = if kept {
                KEPT
            } else {
                "Couldn't transcribe that. Try again."
            };
            let _ = TranscriptionWarning(message.to_string()).emit(app);
        } else {
            log::info!("no speech detected; nothing to paste");
        }
        let _ = TranscriptionComplete {
            paste_error: None,
            saved: false,
        }
        .emit(app);
        return;
    }

    let text = format(app, text, focus.as_ref()).await;
    let pool = app.state::<Database>().pool().await;
    let text = match &pool {
        Ok(pool) => app.state::<Dictionary>().correct(pool, &text).await,
        Err(_) => text,
    };

    // Where the text lands is whatever has focus now, not where recording began.
    let landed = foreground_app().or(focus);
    let saved_id = save(app, pool.ok(), &text, duration_seconds, landed, Some(model)).await;
    let saved = saved_id.is_some();
    let paste_error = crate::platform::injection::type_text(app, &text)
        .await
        .err();
    if let Some(e) = &paste_error {
        log::warn!("paste failed: {e}");
    }
    let _ = TranscriptionComplete { paste_error, saved }.emit(app);
    if let (Some(id), Some(audio)) = (saved_id, kept_audio) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) =
                crate::recordings::store_native(&app, id, audio.samples, audio.sample_rate).await
            {
                log::warn!("could not keep the audio of entry {id}: {e}");
            }
        });
    }
}

async fn keep_if_saving(app: &AppHandle, audio: Option<Audio>, focus: Option<FocusTarget>) -> bool {
    match audio {
        Some(audio) => keep_untranscribed(app, audio, focus).await,
        None => false,
    }
}

/// Save a dictation that gave no text as an entry with only its audio, to be
/// transcribed again from History. False when it holds no speech, saving audio
/// is off, or the save failed.
pub async fn keep_untranscribed(app: &AppHandle, audio: Audio, focus: Option<FocusTarget>) -> bool {
    if !app.state::<Settings>().saved_audio().enabled {
        return false;
    }
    let checked = tauri::async_runtime::spawn_blocking(move || {
        contains_speech(&audio.samples, audio.sample_rate).then_some(audio)
    });
    let Ok(Some(audio)) = checked.await else {
        return false;
    };
    let Ok(pool) = app.state::<Database>().pool().await else {
        return false;
    };
    let repo = TranscriptRepository::new(pool.clone());
    let landed = foreground_app().or(focus);
    let Some(id) = save(app, Some(pool), "", audio.duration_seconds, landed, None).await else {
        return false;
    };
    match crate::recordings::store_native(app, id, audio.samples, audio.sample_rate).await {
        Ok(kept) => kept,
        Err(e) => {
            log::warn!("could not keep the audio of entry {id}: {e}");
            // Without its audio the entry holds nothing.
            let _ = repo.delete_by_id(id).await;
            false
        }
    }
}

const KEPT: &str = "Couldn't transcribe that. Its audio is in your history.";
const ENGINE_FAILED: &str = "Transcription failed unexpectedly. Please try again.";
const SERVER_FAILED: &str = "Your server couldn't transcribe that. Please try again.";
const AUDIO_FAILED: &str = "Couldn't process the recorded audio. Please try again.";

/// A finished decode, cleaned up and ready to format.
struct Decoded {
    text: String,
    /// `false` when the end of the recording may be missing.
    complete: bool,
    /// Voice detection found speech that no words came from.
    heard_speech: bool,
}

/// The engine recovers from its own crashes and hangs, so a failure here
/// only costs this recording.
async fn decode(
    engine: SharedEngine,
    session: Option<LocalAgreementSession>,
    streamed: Option<Streamed>,
    audio: Audio,
    language: Option<String>,
) -> Result<Decoded, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        let language = language.as_deref();
        let Audio {
            samples,
            sample_rate,
            ..
        } = audio;
        let run_buffer = |session| decode_buffer(&engine, session, &samples, sample_rate, language);
        let first = match streamed {
            Some(Streamed { text, truncated }) => Ok(FinalText {
                text,
                complete: !truncated,
            }),
            None => run_buffer(session),
        };
        let speech = || contains_speech(&samples, sample_rate);
        let FinalText { text, complete } = or_retry(first, speech, || run_buffer(None))?;
        // Judged before cleanup, which empties a dictation of only "um".
        let heard_speech = !has_words(&text) && speech();
        let output = engine.output_language(language);
        Ok(Decoded {
            text: clean_up(&text, output.as_deref()),
            complete,
            heard_speech,
        })
    })
    .await
    .unwrap_or_else(|e| {
        log::error!("finalize task died: {e}");
        Err(ENGINE_FAILED)
    })
}

/// The server's `answer`, or its answer to the whole recording sent once more
/// if the dictation failed, as when the connection dropped.
async fn decode_on_server(
    app: &AppHandle,
    answer: Option<Answer>,
    audio: Audio,
    language: Option<String>,
) -> Result<Decoded, &'static str> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let transcript = match answer {
            Some(Ok(transcript)) => transcript,
            failed => {
                let reason = failed.and_then(Result::err).unwrap_or_default();
                log::warn!("the server gave no transcript; sending the recording again: {reason}");
                let pcm = to_16k(&audio.samples, audio.sample_rate).map_err(|e| {
                    log::error!("could not convert the recording: {e}");
                    AUDIO_FAILED
                })?;
                app.state::<Server>()
                    .transcribe(&pcm, language.as_deref(), || false)
                    .map_err(|e| {
                        log::error!("the server failed again: {e}");
                        SERVER_FAILED
                    })?
            }
        };
        let Transcript {
            text,
            complete,
            heard_speech,
            language,
        } = transcript;
        Ok(Decoded {
            text: clean_up(&text, language.as_deref()),
            complete,
            heard_speech,
        })
    })
    .await
    .unwrap_or_else(|e| {
        log::error!("finalize task died: {e}");
        Err(SERVER_FAILED)
    })
}

/// Whisper emits "- " at the start of short utterances.
fn clean_up(text: &str, language: Option<&str>) -> String {
    remove_fillers(strip_leading_dashes(text), language)
}

/// `first`, unless it failed: then the whole recording is decoded `again`,
/// once, from memory. It failed when it lost audio, or found no words in
/// `speech`. A retry that does no better never costs the text already there.
fn or_retry(
    first: Result<FinalText, &'static str>,
    speech: impl Fn() -> bool,
    again: impl FnOnce() -> Result<FinalText, &'static str>,
) -> Result<FinalText, &'static str> {
    let failed = first
        .as_ref()
        .map_or(true, |f| !f.complete || (!has_words(&f.text) && speech()));
    if !failed {
        return first;
    }
    log::warn!("the transcription failed; decoding the whole recording once more");
    match (first, again()) {
        (Ok(first), Ok(retry)) if has_words(&retry.text) => {
            Ok(if retry.complete || !has_words(&first.text) {
                retry
            } else {
                first
            })
        }
        (Ok(first), _) => Ok(first),
        (Err(_), retry) => retry,
    }
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn decode_buffer(
    engine: &TranscriptionEngine,
    session: Option<LocalAgreementSession>,
    samples: &[f32],
    sample_rate: u32,
    language: Option<&str>,
) -> Result<FinalText, &'static str> {
    crate::models::decode::finalize(session, samples, sample_rate, engine, language).map_err(|e| {
        log::error!("finalize failed: {e}");
        AUDIO_FAILED
    })
}

/// Optional LLM formatting. Any failure falls back to the raw transcript, so a
/// misconfigured or unreachable formatter never drops the user's dictation.
async fn format(app: &AppHandle, text: String, focus: Option<&FocusTarget>) -> String {
    let config = app.state::<Settings>().format_config();
    if !config.is_usable() {
        return text;
    }
    let category = focus.map(|f| f.category);
    match crate::text::llm::client::format_transcript(&config, &text, category).await {
        Ok(formatted) => formatted,
        Err(e) => {
            log::warn!("formatter failed ({e}); using the raw transcript");
            let _ = TranscriptionWarning("Pasted without formatting.".to_string()).emit(app);
            text
        }
    }
}

/// A failed save is reported but does not stop the paste. Returns the new
/// entry's id.
async fn save(
    app: &AppHandle,
    pool: Option<sqlx::SqlitePool>,
    text: &str,
    duration_seconds: Option<f64>,
    landed: Option<FocusTarget>,
    model: Option<String>,
) -> Option<i64> {
    #[allow(clippy::cast_possible_wrap)] // word count never exceeds i64::MAX
    let word_count = text.split_whitespace().count() as i64;
    let saved = match pool {
        Some(pool) => TranscriptRepository::new(pool)
            .create(CreateTranscript {
                content: text.to_string(),
                word_count,
                duration_seconds,
                target_app: landed.map(|f| f.name),
                source_name: None,
                model,
                pending: false,
                language: None,
            })
            .await
            .map_err(|e| e.to_string()),
        None => Err("database unavailable".to_string()),
    };
    match saved {
        Ok(saved) => Some(saved.id),
        Err(e) => {
            log::error!("could not save the transcript: {e}");
            let _ = TranscriptionWarning(
                "This dictation couldn't be saved to your history.".to_string(),
            )
            .emit(app);
            None
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session/finalize.rs"]
mod tests;
