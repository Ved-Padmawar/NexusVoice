//! Turn a finished recording into delivered text: decode the tail, clean it
//! up, optionally format it, apply the dictionary, save it, paste it.
//!
//! Runs as a background task the webviews have no part in, so reloading or
//! closing a window cannot drop a dictation.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::data::transcript::{CreateTranscript, TranscriptRepository};
use crate::data::Database;
use crate::models::cache::{EngineCache, EngineLease, SharedEngine};
use crate::models::catalog::ModelEntry;
use crate::models::decode::{contains_speech, finish, Live, Outcome, AUDIO_FAILED};
use crate::models::preprocess::to_16k;
use crate::models::Hints;
use crate::platform::focus::{foreground_app, FocusTarget};
use crate::platform::injection;
use crate::server::dictation::Answer;
use crate::server::Server;
use crate::settings::Settings;
use crate::text::cleanup::{plain, Cleanup, Spoken};
use crate::text::dictionary::Dictionary;

use super::events::{TranscriptionComplete, TranscriptionError, TranscriptionWarning};
use super::learner::Learner;
use super::recorder::{FinishStep, Recorder};

/// How long the user's text waits for the cleanup model.
const CLEANUP_PATIENCE: Duration = Duration::from_secs(2);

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
        live: Live,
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
    pub hints: Hints,
    pub audio: Audio,
    /// App that had focus when recording started: shapes the formatter's output.
    pub focus: Option<FocusTarget>,
}

pub async fn run(app: &AppHandle, recording: Recording) {
    let Recording {
        source,
        hints,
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
    let (model, decoded) = transcribe(app, source, audio, hints.clone()).await;

    let Outcome {
        text,
        complete,
        heard_speech,
        language,
        hinted,
    } = match decoded {
        Ok(outcome) => outcome,
        Err(message) => {
            let kept = keep_if_saving(app, kept_audio, focus).await;
            let message = if kept { KEPT } else { message };
            let _ = TranscriptionError(message.to_string()).emit(app);
            return;
        }
    };
    let text = clean_up(app, text, language, model, hints.vocabulary).await;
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
            let _ = TranscriptionWarning("Didn't hear anything.".to_string()).emit(app);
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
        Ok(pool) => app.state::<Dictionary>().correct(pool, &text, hinted).await,
        Err(_) => text,
    };

    // Where the text lands is whatever has focus now, not where recording began.
    let landed = foreground_app().or(focus);
    let saved_id = save(
        app,
        pool.ok(),
        &text,
        duration_seconds,
        landed,
        Some(model.id.clone()),
    )
    .await;
    let saved = saved_id.is_some();
    let paste_step = if injection::asks_permission(app) {
        FinishStep::Permission
    } else {
        FinishStep::Pasting
    };
    app.state::<Recorder>().waits_on(app, paste_step);
    let paste_error = injection::type_text(app, &text).await.err();
    match &paste_error {
        Some(e) => log::warn!("paste failed: {e}"),
        None => Learner::follow(app, &text),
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

async fn transcribe(
    app: &AppHandle,
    source: Source,
    audio: Audio,
    hints: Hints,
) -> (&'static ModelEntry, Result<Outcome, &'static str>) {
    match source {
        Source::Local {
            engine,
            lease,
            live,
        } => {
            let model = engine.entry;
            let decoded = decode(engine, live, audio, hints).await;
            // A long dictation is use too: the idle clock starts when it ends.
            app.state::<EngineCache>().touch();
            drop(lease);
            (model, decoded)
        }
        Source::Server { answer, model } => {
            (model, decode_on_server(app, answer, audio, hints).await)
        }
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

/// The engine recovers from its own crashes and hangs, so a failure here
/// only costs this recording.
async fn decode(
    engine: SharedEngine,
    live: Live,
    audio: Audio,
    hints: Hints,
) -> Result<Outcome, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        finish(&engine, live, &audio.samples, audio.sample_rate, &hints)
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
    hints: Hints,
) -> Result<Outcome, &'static str> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let reason = match answer {
            Some(Ok(outcome)) => return Ok(outcome),
            Some(Err(reason)) => reason,
            None => String::new(),
        };
        log::warn!("the server gave no transcript; sending the recording again: {reason}");
        let pcm = to_16k(&audio.samples, audio.sample_rate).map_err(|e| {
            log::error!("could not convert the recording: {e}");
            AUDIO_FAILED
        })?;
        let server = app.state::<Server>();
        let recorder = app.state::<Recorder>();
        recorder.waits_on(&app, FinishStep::Reconnecting);
        if server.reconnected(|| false) {
            recorder.waits_on(&app, FinishStep::Transcribing);
        }
        server.transcribe(&pcm, &hints, || false).map_err(|e| {
            log::error!("the server failed again: {e}");
            SERVER_FAILED
        })
    })
    .await
    .unwrap_or_else(|e| {
        log::error!("finalize task died: {e}");
        Err(SERVER_FAILED)
    })
}

async fn clean_up(
    app: &AppHandle,
    text: String,
    language: Option<String>,
    model: &'static ModelEntry,
    vocabulary: Vec<String>,
) -> String {
    let worker = app.clone();
    let instead = plain(&text, language.as_deref());
    let cleaning = tauri::async_runtime::spawn_blocking(move || {
        let spoken = Spoken {
            text: &text,
            language: language.as_deref(),
            family: &model.family,
            vocabulary: &vocabulary,
        };
        let settings = worker.state::<Settings>();
        let cleanup = worker.state::<Cleanup>();
        cleanup.clean(&settings, &spoken)
    });
    match tokio::time::timeout(CLEANUP_PATIENCE, cleaning).await {
        Ok(Ok(cleaned)) => cleaned,
        Ok(Err(e)) => {
            log::error!("cleanup task died: {e}");
            instead
        }
        Err(_) => {
            log::warn!("speech not cleaned up in time");
            instead
        }
    }
}

/// Optional LLM formatting. Any failure falls back to the raw transcript, so a
/// misconfigured or unreachable formatter never drops the user's dictation.
async fn format(app: &AppHandle, text: String, focus: Option<&FocusTarget>) -> String {
    let config = app.state::<Settings>().format_config();
    if !config.is_usable() {
        return text;
    }
    app.state::<Recorder>()
        .waits_on(app, FinishStep::Formatting);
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
