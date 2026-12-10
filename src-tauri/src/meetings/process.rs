//! Processing one meeting: transcribe it, label its speakers, summarize it,
//! save it. Runs on a blocking thread that takes meetings off the queue.

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;

use tauri::async_runtime::block_on;

use tauri::{AppHandle, Manager};

use super::assign;
use super::{Meetings, Phase, Processing, Running};
use crate::data::repositories::meeting::MeetingRepository;
use crate::data::rows::meeting::{MeetingSegment, MeetingStatus};
use crate::data::Database;
use crate::engine::Canceller;
use crate::jobs::{Stop, Work};
use crate::models::diarizer::Diarizer;
use crate::models::library::ModelLibrary;
use crate::models::transcript::strip_leading_dashes;
use crate::models::TranscriptionEngine;
use crate::recordings::wav;
use crate::settings::Settings;
use crate::text::dictionary::Dictionary;
use crate::text::llm::client::summarize_meeting;
use crate::text::remove_fillers;

pub const CANCELLED: &str = "Processing was cancelled.";

/// How a meeting's processing ended.
enum Outcome {
    Done,
    Cancelled,
    Failed(String),
}

/// Process queued meetings until there are none, keeping the speech engine
/// loaded while the next meeting uses its model.
pub fn work(app: &AppHandle) {
    let canceller = Canceller::default();
    let mut engine = None;
    while let Some((id, stop)) = next(app, &canceller) {
        // A panic fails this meeting only; the queue still has to move on, on
        // a fresh engine.
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            run(app, id, &stop, &canceller, &mut engine)
        }))
        .unwrap_or_else(|_| {
            log::error!("processing meeting {id} panicked");
            engine = None;
            Outcome::Failed("Processing stopped unexpectedly.".to_string())
        });
        let failure = match outcome {
            Outcome::Done => None,
            Outcome::Cancelled => Some(CANCELLED.to_string()),
            Outcome::Failed(message) => Some(message),
        };
        if let Some(message) = failure {
            let failed = repository(app)
                .and_then(|repo| block_on(repo.fail(id, &message)).map_err(|e| e.to_string()));
            if let Err(e) = failed {
                log::warn!("could not record the failure of meeting {id}: {e}");
            }
        }
        app.state::<Meetings>().edit(|state| state.running = None);
    }
}

fn repository(app: &AppHandle) -> Result<MeetingRepository, String> {
    block_on(app.state::<Database>().pool())
        .map(MeetingRepository::new)
        .map_err(|e| e.0)
}

/// Take the next queued meeting. `None` once the queue is empty.
fn next(app: &AppHandle, canceller: &Canceller) -> Option<(i64, Arc<Stop>)> {
    let stop = Arc::new(Stop::default());
    app.state::<Meetings>().edit(|state| {
        let Some(id) = state.queue.pop_front() else {
            state.working = false;
            return None;
        };
        state.running = Some(Running {
            view: Processing {
                id,
                phase: Phase::Transcribing,
                progress: 0.0,
                paused: false,
            },
            stop: Arc::clone(&stop),
            canceller: canceller.clone(),
        });
        Some((id, stop))
    })
}

fn update(app: &AppHandle, change: impl FnOnce(&mut Processing)) {
    app.state::<Meetings>().edit(|state| {
        if let Some(running) = state.running.as_mut() {
            change(&mut running.view);
        }
    });
}

fn enter(app: &AppHandle, phase: Phase) {
    update(app, |view| {
        view.phase = phase;
        view.progress = 0.0;
        view.paused = false;
    });
}

fn run(
    app: &AppHandle,
    id: i64,
    stop: &Stop,
    canceller: &Canceller,
    engine: &mut Option<TranscriptionEngine>,
) -> Outcome {
    match process(app, id, stop, canceller, engine) {
        Ok(Some(())) => Outcome::Done,
        Ok(None) => Outcome::Cancelled,
        Err(message) => Outcome::Failed(message),
    }
}

/// `None` when the meeting was cancelled or deleted.
fn process(
    app: &AppHandle,
    id: i64,
    stop: &Stop,
    canceller: &Canceller,
    engine: &mut Option<TranscriptionEngine>,
) -> Result<Option<()>, String> {
    let db_error = |e: sqlx::Error| {
        log::warn!("meetings database operation failed: {e}");
        "Couldn't reach your meetings.".to_string()
    };
    let repo = repository(app)?;
    let Some(meeting) = block_on(repo.get(id)).map_err(db_error)? else {
        return Ok(None);
    };
    block_on(repo.set_status(id, MeetingStatus::Processing)).map_err(db_error)?;

    let settings = app.state::<Settings>();
    let library = app.state::<ModelLibrary>();
    let model = settings.active_model();
    let diarizer = settings.diarizer();
    // Before the long part, so a missing model fails at once.
    if !library.is_downloaded(model) {
        return Err("Download a speech model first.".to_string());
    }
    if !library.is_downloaded(diarizer) {
        return Err(format!("Download {} first.", diarizer.display_name));
    }

    let audio_file = meeting.audio_file.ok_or("This meeting has no audio.")?;
    let path = app.state::<Meetings>().audio_path(&audio_file);
    let samples = read_audio(id, &path)?;

    let work = Work {
        app,
        stop,
        canceller,
        paused: &|paused| update(app, |view| view.paused = paused),
    };
    let language = settings.language();
    let language = language.as_deref();
    let Some(engine) = work.engine(engine, model)? else {
        return Ok(None);
    };
    let mut pieces = Vec::new();
    let transcribed = work.decode_chunks(
        engine,
        &samples,
        language,
        &|progress| update(app, |view| view.progress = progress),
        |chunk, decoded| pieces.extend(assign::pieces(&chunk, &decoded.segments)),
    )?;
    if transcribed.is_none() {
        return Ok(None);
    }
    if pieces.is_empty() {
        return Err("No speech was found in that audio.".to_string());
    }

    enter(app, Phase::Labelling);
    let app_data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let models_dir = library.dir().to_path_buf();
    // Loaded for this and dropped as it ends.
    let turns = work.yielding(|mark| {
        let loaded = Diarizer::new(
            &models_dir,
            &app_data_dir,
            diarizer,
            canceller.clone(),
            mark,
        )?;
        loaded.diarize(mark, &samples)
    });
    let Some(turns) = turns.transpose()? else {
        return Ok(None);
    };
    let mut segments = assign::segments(pieces, &turns);
    clean(
        app,
        &mut segments,
        engine.output_language(language).as_deref(),
    )?;

    let meetings = settings.meetings();
    let summary = if meetings.summary {
        summarize(app, &settings, id, &segments)
    } else {
        None
    };

    if !stop.commit() {
        return Ok(None);
    }
    let kept = meetings.keep_audio.then_some(audio_file.as_str());
    if !block_on(repo.complete(id, &segments, summary.as_deref(), kept)).map_err(db_error)? {
        // Deleted meanwhile; its delete took the audio.
        return Ok(None);
    }
    if kept.is_none() {
        if let Err(e) = std::fs::remove_file(&path) {
            log::warn!("could not delete the audio of meeting {id}: {e}");
        }
    }
    Ok(Some(()))
}

/// The transcript the summary is written from, a line per segment.
fn labelled(segments: &[MeetingSegment]) -> String {
    segments
        .iter()
        .map(|segment| format!("Speaker {}: {}", segment.speaker, segment.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The meeting's notes, when a formatter is set up to write them. A failure
/// only leaves the meeting without notes.
fn summarize(
    app: &AppHandle,
    settings: &Settings,
    id: i64,
    segments: &[MeetingSegment],
) -> Option<String> {
    let config = settings.format_config();
    if !config.is_usable() {
        return None;
    }
    enter(app, Phase::Summarizing);
    match block_on(summarize_meeting(&config, &labelled(segments))) {
        Ok(summary) => Some(summary),
        Err(e) => {
            log::warn!("could not summarize meeting {id}: {e}");
            None
        }
    }
}

fn read_audio(id: i64, path: &Path) -> Result<Vec<f32>, String> {
    std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| wav::decode(&bytes))
        .map_err(|e| {
            log::warn!("could not read the audio of meeting {id}: {e}");
            "The meeting's audio couldn't be read.".to_string()
        })
}

/// Take the fillers out of the segments' text and correct it with the
/// dictionary, then drop the segments that leaves empty.
fn clean(
    app: &AppHandle,
    segments: &mut Vec<MeetingSegment>,
    language: Option<&str>,
) -> Result<(), String> {
    let pool = block_on(app.state::<Database>().pool()).map_err(|e| e.0)?;
    let dictionary = app.state::<Dictionary>();
    for segment in segments.iter_mut() {
        let text = remove_fillers(strip_leading_dashes(&segment.text), language);
        segment.text = block_on(dictionary.correct(&pool, &text));
    }
    segments.retain(|segment| !segment.text.is_empty());
    if segments.is_empty() {
        return Err("No speech was found in that audio.".to_string());
    }
    Ok(())
}
