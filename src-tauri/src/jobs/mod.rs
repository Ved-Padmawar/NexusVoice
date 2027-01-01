//! Background transcription of a History entry's audio: an imported file, or
//! a re-transcription. Jobs queue and run one at a time, in chunks, on the
//! server if one transcribes, else on an engine of their own, which stays
//! loaded while the queue has jobs for its model. Dictation goes first: a
//! recording that starts cuts the job's work, which is redone once the
//! recording is done.

mod chunks;

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio_util::sync::CancellationToken;

use crate::data::transcript::{CreateTranscript, Transcript, TranscriptRepository};
use crate::data::Database;
use crate::engine::CancelMark;
use crate::mirror::{Patch, Slice, Store};
use crate::models::catalog::{self, ModelEntry};
use crate::models::decode::contains_speech;
use crate::models::library::ModelLibrary;
use crate::models::preprocess::normalize_level;
use crate::models::transcript::{join_words, Word};
use crate::models::{Hints, Pass, TranscriptionEngine};
use crate::recordings::{Recordings, TranscriptResponse};
use crate::server::Server;
use crate::settings::Settings;
use crate::sync::lock_recovering;
use crate::text::cleanup::{Cleanup, Spoken};
use crate::text::dictionary::Dictionary;
use crate::turns::Turns;

const RATE: u32 = 16_000;
/// How often a job waiting for the server looks again.
const POLL: Duration = Duration::from_millis(250);
/// How much of an entry's text labels its re-transcription.
const LABEL_CHARS: usize = 80;
/// The longest file an import takes; its decoded samples are held in memory.
const MAX_IMPORT: Duration = Duration::from_hours(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum JobKind {
    Retranscribe,
    Import,
}

/// A queued or running job.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    pub transcript_id: i64,
    pub kind: JobKind,
    /// What the job is about: the file's name, or the start of the entry's text.
    pub label: String,
    pub model: String,
    /// Waiting for the jobs ahead of it.
    pub queued: bool,
    /// 0 to 1.
    pub progress: f64,
    /// Waiting for a recording to finish.
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum JobOutcome {
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobFinish {
    pub transcript_id: i64,
    pub kind: JobKind,
    pub outcome: JobOutcome,
    /// What a re-transcription replaced, which Undo restores.
    pub previous: Option<Previous>,
    /// The entry with its new text. An import that wasn't done is deleted.
    pub entry: Option<TranscriptResponse>,
    /// Why the job failed, for the user.
    pub message: Option<String>,
}

/// A transcription job ended, by finishing, being cancelled or failing.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct JobFinished(pub JobFinish);

/// An entry's text and model before a re-transcription.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Previous {
    pub text: String,
    pub model: Option<String>,
}

struct Job {
    transcript_id: i64,
    kind: JobKind,
    label: String,
    /// The model active when it was queued. It runs on another one if who
    /// transcribes has changed since and that computer lacks this one.
    model: &'static ModelEntry,
    language: Option<String>,
}

impl Job {
    fn snapshot(&self) -> JobSnapshot {
        JobSnapshot {
            transcript_id: self.transcript_id,
            kind: self.kind,
            label: self.label.clone(),
            model: self.model.display_name.clone(),
            queued: true,
            progress: 0.0,
            paused: false,
        }
    }
}

/// A job's cancel switch. Once the job commits, a cancel is refused, so a
/// cancelled job never saves.
#[derive(Default)]
struct Stop {
    state: AtomicU8,
    /// Wakes the job where it waits.
    cancelled: CancellationToken,
}

impl Stop {
    const RUNNING: u8 = 0;
    const CANCELLED: u8 = 1;
    const COMMITTED: u8 = 2;

    /// False when the job already committed.
    fn cancel(&self) -> bool {
        let cancelled = self.swap(Self::CANCELLED);
        if cancelled {
            self.cancelled.cancel();
        }
        cancelled
    }

    fn cancelled(&self) -> bool {
        self.cancelled.is_cancelled()
    }

    /// False when the job was cancelled first.
    fn commit(&self) -> bool {
        self.swap(Self::COMMITTED)
    }

    fn swap(&self, to: u8) -> bool {
        self.state
            .compare_exchange(Self::RUNNING, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

struct Running {
    snapshot: JobSnapshot,
    stop: Arc<Stop>,
}

#[derive(Default)]
struct State {
    running: Option<Running>,
    queue: VecDeque<Job>,
    /// A thread is taking jobs off the queue.
    working: bool,
}

impl State {
    /// The running job, then the queued ones in order.
    fn list(&self) -> Vec<JobSnapshot> {
        self.running
            .iter()
            .map(|running| running.snapshot.clone())
            .chain(self.queue.iter().map(Job::snapshot))
            .collect()
    }
}

#[derive(Clone, PartialEq)]
struct JobList(Vec<JobSnapshot>);

impl Slice for JobList {
    fn patch(&self) -> Patch {
        Patch::Jobs(self.0.clone())
    }
}

pub struct Jobs {
    state: Mutex<State>,
    /// What the windows see; sent by `edit` under the state's lock.
    list: Store<JobList>,
}

impl Jobs {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
            list: Store::new(JobList(Vec::new())),
        }
    }

    /// Change the queue, and send its job list while still holding it, so the
    /// windows see every change in order.
    fn edit<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = lock_recovering(&self.state);
        let out = change(&mut state);
        let list = state.list();
        self.list.set(|shown| shown.0 = list);
        out
    }

    fn has(state: &State, transcript_id: i64) -> bool {
        state
            .running
            .as_ref()
            .is_some_and(|running| running.snapshot.transcript_id == transcript_id)
            || state
                .queue
                .iter()
                .any(|job| job.transcript_id == transcript_id)
    }

    /// Queue `job`, re-transcriptions ahead of imports: someone is waiting on
    /// those. False when the entry already has a job.
    fn enqueue(app: &AppHandle, job: Job) -> bool {
        let queued = app.state::<Self>().edit(|state| {
            if Self::has(state, job.transcript_id) {
                return None;
            }
            let at = match job.kind {
                JobKind::Retranscribe => state
                    .queue
                    .iter()
                    .take_while(|queued| queued.kind == JobKind::Retranscribe)
                    .count(),
                JobKind::Import => state.queue.len(),
            };
            state.queue.insert(at, job);
            Some(!std::mem::replace(&mut state.working, true))
        });
        let Some(start) = queued else {
            return false;
        };
        if start {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || work(&app));
        }
        true
    }

    /// Start the next job. `None` once the queue is empty.
    fn next(app: &AppHandle) -> Option<(Job, Arc<Stop>)> {
        let stop = Arc::new(Stop::default());
        app.state::<Self>().edit(|state| {
            let Some(job) = state.queue.pop_front() else {
                state.working = false;
                return None;
            };
            let snapshot = JobSnapshot {
                queued: false,
                ..job.snapshot()
            };
            state.running = Some(Running {
                snapshot,
                stop: Arc::clone(&stop),
            });
            Some((job, stop))
        })
    }

    fn update(app: &AppHandle, change: impl FnOnce(&mut JobSnapshot)) {
        app.state::<Self>().edit(|state| {
            if let Some(running) = state.running.as_mut() {
                change(&mut running.snapshot);
            }
        });
    }
}

/// Decode `path`, add it to History as a pending entry with its audio, and
/// queue its transcription. Adds nothing when the file can't be read.
pub async fn import(
    app: &AppHandle,
    path: &Path,
    model: &'static ModelEntry,
    language: Option<String>,
) -> Result<(), String> {
    let samples = {
        let path = path.to_path_buf();
        tauri::async_runtime::spawn_blocking(move || {
            crate::audio::file::decode_16k(&path, MAX_IMPORT)
        })
        .await
        .map_err(|e| {
            log::error!("audio file decode died: {e}");
            "Couldn't read that file.".to_string()
        })??
    };
    #[allow(clippy::cast_precision_loss)] // sample counts fit f64 exactly
    let seconds = samples.len() as f64 / f64::from(RATE);
    let label = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let repo = TranscriptRepository::new(app.state::<Database>().pool().await.map_err(|e| e.0)?);
    let entry = repo
        .create(CreateTranscript {
            content: String::new(),
            word_count: 0,
            duration_seconds: Some(seconds),
            target_app: None,
            source_name: Some(label.clone()),
            model: Some(model.id.clone()),
            pending: true,
            language: language.clone(),
        })
        .await
        .map_err(|e| e.to_string())?;
    match crate::recordings::store(app, entry.id, samples).await {
        Ok(true) => {}
        Ok(false) => return Err("The imported entry was deleted.".to_string()),
        Err(e) => {
            log::warn!("could not keep the audio of entry {}: {e}", entry.id);
            let _ = repo.delete_by_id(entry.id).await;
            return Err("Couldn't save that file's audio.".to_string());
        }
    }
    Jobs::enqueue(
        app,
        Job {
            transcript_id: entry.id,
            kind: JobKind::Import,
            label,
            model,
            language,
        },
    );
    Ok(())
}

/// Queue `entry`'s saved audio to be transcribed again with `model`. False
/// when it already has a job.
pub fn retranscribe(app: &AppHandle, entry: &Transcript, model: &'static ModelEntry) -> bool {
    Jobs::enqueue(
        app,
        Job {
            transcript_id: entry.id,
            kind: JobKind::Retranscribe,
            label: if entry.content.is_empty() {
                "Untranscribed dictation".to_string()
            } else {
                entry.content.chars().take(LABEL_CHARS).collect()
            },
            model,
            language: app.state::<Settings>().language(),
        },
    )
}

/// Queue again the imports a quit interrupted.
pub async fn resume(app: &AppHandle) -> Result<(), String> {
    let repo = TranscriptRepository::new(app.state::<Database>().pool().await.map_err(|e| e.0)?);
    for import in repo.pending().await.map_err(|e| e.to_string())? {
        let model = import
            .model
            .as_deref()
            .and_then(catalog::find)
            .unwrap_or_else(|| app.state::<Settings>().active_model());
        Jobs::enqueue(
            app,
            Job {
                transcript_id: import.id,
                kind: JobKind::Import,
                label: import.source_name.unwrap_or_default(),
                model,
                language: import.language,
            },
        );
    }
    Ok(())
}

/// Stop entry `transcript_id`'s job at once, queued or running. Too late once
/// it is saving.
pub async fn cancel(app: &AppHandle, transcript_id: i64) {
    let dropped = app.state::<Jobs>().edit(|state| match &state.running {
        // A running job reports its own end.
        Some(running) if running.snapshot.transcript_id == transcript_id => {
            if running.stop.cancel() {
                app.state::<Turns>().jobs().cancel();
            }
            None
        }
        _ => {
            let at = state
                .queue
                .iter()
                .position(|job| job.transcript_id == transcript_id);
            at.and_then(|at| state.queue.remove(at))
        }
    });
    let Some(job) = dropped else {
        return;
    };
    // Like a job that ran: its import is gone before the window hears it ended.
    if job.kind == JobKind::Import {
        discard(app, job.transcript_id).await;
    }
    let _ = JobFinished(finish_of(&job, Outcome::Cancelled)).emit(app);
}

/// Run queued jobs until there are none, on a blocking thread, keeping the
/// engine loaded while the next job uses its model.
fn work(app: &AppHandle) {
    let mut engine = None;
    while let Some((job, stop)) = Jobs::next(app) {
        // A panic fails this job only; the queue still has to move on, on a
        // fresh engine.
        let outcome =
            std::panic::catch_unwind(AssertUnwindSafe(|| run(app, &job, &stop, &mut engine)))
                .unwrap_or_else(|_| {
                    log::error!("transcription job {} panicked", job.transcript_id);
                    engine = None;
                    Outcome::Failed("The transcription stopped unexpectedly.".to_string())
                });
        let finish = finish_of(&job, outcome);
        if job.kind == JobKind::Import && finish.outcome != JobOutcome::Done {
            tauri::async_runtime::block_on(discard(app, job.transcript_id));
        }
        app.state::<Jobs>().edit(|state| state.running = None);
        let _ = JobFinished(finish).emit(app);
    }
}

struct Done {
    previous: Option<Previous>,
    entry: TranscriptResponse,
}

/// How a job ended.
enum Outcome {
    Done(Box<Done>),
    Cancelled,
    Failed(String),
}

fn finish_of(job: &Job, outcome: Outcome) -> JobFinish {
    let (outcome, previous, entry, message) = match outcome {
        Outcome::Done(done) => (JobOutcome::Done, done.previous, Some(done.entry), None),
        Outcome::Cancelled => (JobOutcome::Cancelled, None, None, None),
        Outcome::Failed(message) => (JobOutcome::Failed, None, None, Some(message)),
    };
    JobFinish {
        transcript_id: job.transcript_id,
        kind: job.kind,
        outcome,
        previous,
        entry,
        message,
    }
}

/// Delete an import that didn't finish: its entry and its audio.
async fn discard(app: &AppHandle, transcript_id: i64) {
    let deleted = async {
        let repo =
            TranscriptRepository::new(app.state::<Database>().pool().await.map_err(|e| e.0)?);
        repo.delete_by_id(transcript_id)
            .await
            .map_err(|e| e.to_string())?;
        crate::recordings::remove(app, transcript_id).await
    };
    if let Err(e) = deleted.await {
        log::warn!("could not discard the import of entry {transcript_id}: {e}");
    }
}

/// The whole job, on a blocking thread.
fn run(
    app: &AppHandle,
    job: &Job,
    stop: &Stop,
    engine: &mut Option<TranscriptionEngine>,
) -> Outcome {
    let samples = match app.state::<Recordings>().read(job.transcript_id) {
        Ok(samples) => samples,
        Err(e) => {
            log::warn!(
                "could not read the audio of entry {}: {e}",
                job.transcript_id
            );
            return Outcome::Failed("The saved audio couldn't be read.".to_string());
        }
    };
    let settings = app.state::<Settings>();
    let hints = Hints {
        language: job.language.clone(),
        vocabulary: app.state::<Dictionary>().vocabulary(),
    };
    let (model, transcribed) = loop {
        let server_id = settings.server_id();
        let model = match server_id {
            Some(id) => {
                // Its model is known once it has answered.
                wait_for_server(app, id, stop);
                settings.active_model()
            }
            None => match local_model(app, job.model) {
                Some(model) => model,
                None => return Outcome::Failed("Download a model first.".to_string()),
            },
        };
        Jobs::update(app, |snapshot| {
            snapshot.model.clone_from(&model.display_name);
        });
        let transcribed = if let Some(id) = server_id {
            *engine = None;
            transcribe_on_server(app, model, &hints, id, &samples, stop)
        } else {
            transcribe_here(app, model, &hints, &samples, stop, engine)
        };
        // Leaving a server ends its connection, and the job with it.
        if transcribed.is_err() && settings.server_id() != server_id {
            log::info!("who transcribes changed during a job; running it again");
            continue;
        }
        break (model, transcribed);
    };
    let cleaned = match transcribed {
        Ok(Some(cleaned)) => cleaned,
        Ok(None) => return Outcome::Cancelled,
        Err(message) => return Outcome::Failed(message),
    };
    if cleaned.text.is_empty() {
        return Outcome::Failed("No speech was found in that audio.".to_string());
    }
    if !stop.commit() {
        return Outcome::Cancelled;
    }
    match tauri::async_runtime::block_on(save(app, job, &cleaned, &model.id)) {
        Ok(done) => Outcome::Done(Box::new(done)),
        Err(message) => Outcome::Failed(message),
    }
}

/// `queued` while it is on disk, else the active model; `None` with none here.
fn local_model(app: &AppHandle, queued: &'static ModelEntry) -> Option<&'static ModelEntry> {
    if app.state::<ModelLibrary>().is_downloaded(queued) {
        return Some(queued);
    }
    tauri::async_runtime::block_on(ModelLibrary::find_usable(app))
}

/// Hold here while the server just switched to is still connecting.
fn wait_for_server(app: &AppHandle, id: u32, stop: &Stop) {
    let server = app.state::<Server>();
    let settings = app.state::<Settings>();
    while server.is_connecting(id) && settings.is_using(id) && !stop.cancelled() {
        std::thread::sleep(POLL);
    }
}

/// Transcribe on the server with `id`, until another computer is chosen.
fn transcribe_on_server(
    app: &AppHandle,
    model: &ModelEntry,
    hints: &Hints,
    id: u32,
    samples: &[f32],
    stop: &Stop,
) -> Result<Option<Cleaned>, String> {
    let turns = app.state::<Turns>();
    let server = app.state::<Server>();
    let settings = app.state::<Settings>();
    transcribe(app, model, hints, samples, stop, |mark, pcm| {
        decode_on_server(&server, pcm, hints, || {
            turns.jobs().mark() != mark || !settings.is_using(id)
        })
    })
}

/// Transcribe on `model`, loading it into `engine` unless it is there already.
fn transcribe_here(
    app: &AppHandle,
    model: &'static ModelEntry,
    hints: &Hints,
    samples: &[f32],
    stop: &Stop,
    engine: &mut Option<TranscriptionEngine>,
) -> Result<Option<Cleaned>, String> {
    // The previous model goes before the next one loads.
    let engine = match engine.take().filter(|loaded| loaded.entry.id == model.id) {
        Some(loaded) => engine.insert(loaded),
        None => match load_engine(app, model, stop)? {
            Some(loaded) => engine.insert(loaded),
            None => return Ok(None),
        },
    };
    transcribe(app, model, hints, samples, stop, |mark, pcm| {
        decode(engine, mark, pcm, hints)
    })
}

/// Write the job's text, dictionary-corrected, into its entry.
async fn save(
    app: &AppHandle,
    job: &Job,
    cleaned: &Cleaned,
    model_id: &str,
) -> Result<Done, String> {
    let pool = app.state::<Database>().pool().await.map_err(|e| e.0)?;
    let text = app
        .state::<Dictionary>()
        .correct(&pool, &cleaned.text, cleaned.hinted)
        .await;
    let repo = TranscriptRepository::new(pool);
    let deleted = || "That entry was deleted.".to_string();
    let (old_text, old_model, mut entry) = repo
        .set_text(job.transcript_id, &text, model_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(deleted)?;
    // No longer pending, an import's audio counts toward the limit now.
    // Trimmed before the entry is read, so it never offers a deleted file.
    if let Err(e) = crate::recordings::apply_limit(app).await {
        log::warn!("could not apply the saved audio limit: {e}");
    }
    entry.has_audio = repo
        .get_by_id(job.transcript_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(deleted)?
        .has_audio;
    Ok(Done {
        // A dictation kept as audio only has no text to go back to.
        previous: (job.kind == JobKind::Retranscribe && !old_text.is_empty()).then_some(Previous {
            text: old_text,
            model: old_model,
        }),
        entry: TranscriptResponse::new(entry, &app.state::<Recordings>()),
    })
}

/// An engine of the jobs' own for `model`, so a job never holds dictation's.
/// `None` when the job was cancelled.
fn load_engine(
    app: &AppHandle,
    model: &'static ModelEntry,
    stop: &Stop,
) -> Result<Option<TranscriptionEngine>, String> {
    let app_data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let models_dir = app.state::<ModelLibrary>().dir().to_path_buf();
    let canceller = app.state::<Turns>().jobs().clone();
    let loaded = yielding(app, stop, |mark| {
        TranscriptionEngine::new(
            &models_dir,
            &app_data_dir,
            model,
            canceller.clone(),
            mark,
            // The windows follow dictation's engine only.
            Box::new(|_| {}),
        )
    });
    loaded.transpose()
}

struct DecodedChunk {
    words: Vec<Word>,
    /// `false` when words may be missing.
    complete: bool,
    /// The text's language, if known.
    language: Option<String>,
    /// The model was listening for the vocabulary.
    hinted: bool,
}

struct Cleaned {
    text: String,
    hinted: bool,
}

fn decode(
    engine: &TranscriptionEngine,
    mark: CancelMark,
    pcm: &[f32],
    hints: &Hints,
) -> Result<DecodedChunk, String> {
    let decoded =
        engine.transcribe_segments(mark, &normalize_level(pcm), "", Pass::Final, hints)?;
    Ok(DecodedChunk {
        words: decoded.segments.into_iter().flat_map(|s| s.words).collect(),
        complete: !decoded.truncated,
        language: engine.output_language(hints),
        hinted: engine.supports_vocabulary(),
    })
}

fn decode_on_server(
    server: &Server,
    pcm: &[f32],
    hints: &Hints,
    cancelled: impl Fn() -> bool,
) -> Result<DecodedChunk, String> {
    server.reconnected(&cancelled);
    let transcript = server.transcribe(pcm, hints, cancelled)?;
    Ok(DecodedChunk {
        words: vec![Word {
            text: transcript.text,
            start_cs: None,
        }],
        complete: transcript.complete,
        language: transcript.language,
        hinted: transcript.hinted,
    })
}

/// Decode chunk by chunk, and clean up the text. `None` when cancelled.
fn transcribe(
    app: &AppHandle,
    model: &ModelEntry,
    hints: &Hints,
    samples: &[f32],
    stop: &Stop,
    decode: impl Fn(CancelMark, &[f32]) -> Result<DecodedChunk, String>,
) -> Result<Option<Cleaned>, String> {
    let mut words = Vec::new();
    let mut language = None;
    let mut hinted = false;
    let mut start = 0;
    for end in chunks::ends(samples) {
        let chunk = &samples[start..end];
        start = end;
        if contains_speech(chunk, RATE) {
            let decoded = yielding(app, stop, |mark| decode(mark, chunk));
            let Some(decoded) = decoded.transpose()? else {
                return Ok(None);
            };
            // A cut-short chunk would lose words without saying so.
            if !decoded.complete {
                return Err(
                    "Part of the audio couldn't be transcribed, so nothing was changed."
                        .to_string(),
                );
            }
            words.extend(decoded.words);
            language = decoded.language;
            hinted = decoded.hinted;
        } else if stop.cancelled() {
            return Ok(None);
        }
        #[allow(clippy::cast_precision_loss)] // sample counts fit f64 exactly
        let progress = end as f64 / samples.len() as f64;
        Jobs::update(app, |snapshot| snapshot.progress = progress);
    }
    let spoken = Spoken {
        text: &join_words(&words),
        language: language.as_deref(),
        family: &model.family,
        vocabulary: &hints.vocabulary,
    };
    let settings = app.state::<Settings>();
    let text = app.state::<Cleanup>().clean(&settings, &spoken);
    Ok(Some(Cleaned { text, hinted }))
}

/// Run `work` on the jobs' turn: a recording that starts cuts it, and it runs
/// again once the recording is done. `None` when the job was cancelled.
fn yielding<T>(
    app: &AppHandle,
    stop: &Stop,
    mut work: impl FnMut(CancelMark) -> Result<T, String>,
) -> Option<Result<T, String>> {
    let turns = app.state::<Turns>();
    loop {
        let mark = turns.jobs().mark();
        wait_for_recording(app, stop);
        if stop.cancelled() {
            return None;
        }
        let result = work(mark);
        if stop.cancelled() {
            return None;
        }
        if result.is_err() && turns.jobs().mark() != mark {
            log::info!("a recording cut background work short; running it again");
            continue;
        }
        return Some(result);
    }
}

/// Hold here while a recording, this PC's or another device's, is in progress
/// or being finished.
fn wait_for_recording(app: &AppHandle, stop: &Stop) {
    let turns = app.state::<Turns>();
    if turns.is_free() {
        return;
    }
    Jobs::update(app, |snapshot| snapshot.paused = true);
    tauri::async_runtime::block_on(stop.cancelled.run_until_cancelled(turns.until_free()));
    Jobs::update(app, |snapshot| snapshot.paused = false);
}

#[cfg(test)]
#[path = "../../tests/unit/jobs/mod.rs"]
mod tests;
