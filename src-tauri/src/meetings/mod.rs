//! Meetings: recorded live (the microphone, and the computer's sound when
//! asked) or imported from a file. A recording streams into a WAV as it goes.
//! Once it ends, the meeting is queued for processing: transcribed, labelled
//! with its speakers, optionally summarized, and saved. The queue runs one
//! meeting at a time, on the background engine History's jobs share
//! (`jobs::Background`).

mod assign;
pub mod export;
mod process;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::audio::meeting_capture::{AudioSource, CaptureEvent, MeetingCapture};
use crate::bridge::events::MeetingRecordingEnded;
use crate::data::repositories::meeting::{MeetingRepository, NewMeeting};
use crate::data::rows::meeting::{Meeting, MeetingSource, MeetingStatus};
use crate::data::{Database, DbUnavailable};
use crate::engine::Canceller;
use crate::jobs::Stop;
use crate::mirror::{Patch, Slice, Store};
use crate::models::library::ModelLibrary;
use crate::recordings::wav::{self, Appender};
use crate::settings::Settings;
use crate::sync::lock_recovering;

/// The longest meeting, imported or recorded: its samples are held in memory
/// while it is processed, and diarization takes the whole recording in one
/// frame.
const MAX_LENGTH: Duration = Duration::from_hours(4);
/// How much recorded audio passes between two updates of the level and time
/// the windows show: a quarter second.
const REPORT_EVERY: usize = wav::SAMPLE_RATE as usize / 4;

/// A meeting being recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveMeeting {
    pub id: i64,
    pub elapsed_ms: i64,
    /// Peak of the latest quarter second, 0 to 1.
    pub level: f32,
    /// The computer's sound is being recorded too.
    pub system_audio: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Transcribing,
    Labelling,
    Summarizing,
}

/// The meeting being processed.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Processing {
    pub id: i64,
    pub phase: Phase,
    /// 0 to 1 through the phase. Only transcribing reports it; the others
    /// stay at 0 until they are done.
    pub progress: f64,
    /// Waiting for a dictation to finish.
    pub paused: bool,
}

/// What the windows show of meetings in progress.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSession {
    pub recording: Option<LiveMeeting>,
    pub processing: Option<Processing>,
    /// Waiting for the one being processed, in order.
    pub queued: Vec<i64>,
}

impl Slice for MeetingSession {
    fn patch(&self) -> Patch {
        Patch::MeetingSession(self.clone())
    }
}

#[derive(Debug)]
pub enum MeetingError {
    AlreadyRecording,
    NotRecording,
    /// Asked of a meeting that is still being recorded.
    StillRecording,
    NotFound,
    /// A model processing needs isn't downloaded.
    ModelMissing(String),
    /// The user's file or choice is what's wrong.
    Invalid(String),
    Failed(String),
}

fn db_error(e: &sqlx::Error) -> String {
    log::warn!("meetings database operation failed: {e}");
    "Couldn't reach your meetings. Try again in a moment.".to_string()
}

impl From<sqlx::Error> for MeetingError {
    fn from(e: sqlx::Error) -> Self {
        Self::Failed(db_error(&e))
    }
}

impl From<DbUnavailable> for MeetingError {
    fn from(e: DbUnavailable) -> Self {
        Self::Failed(e.0)
    }
}

struct Live {
    view: LiveMeeting,
    capture: MeetingCapture,
    /// Writes the audio to its file until the capture ends.
    writer: JoinHandle<()>,
}

struct Running {
    view: Processing,
    stop: Arc<Stop>,
    /// Reaches the engines the meeting's processing loads.
    canceller: Canceller,
}

#[derive(Default)]
struct State {
    live: Option<Live>,
    running: Option<Running>,
    queue: VecDeque<i64>,
    /// A thread is taking meetings off the queue.
    working: bool,
}

impl State {
    fn session(&self) -> MeetingSession {
        MeetingSession {
            recording: self.live.as_ref().map(|live| live.view.clone()),
            processing: self.running.as_ref().map(|running| running.view.clone()),
            queued: self.queue.iter().copied().collect(),
        }
    }

    fn has(&self, id: i64) -> bool {
        self.queue.contains(&id)
            || self
                .running
                .as_ref()
                .is_some_and(|running| running.view.id == id)
    }
}

pub struct Meetings {
    /// Where the meetings' WAVs are.
    dir: PathBuf,
    /// Held while a recording starts, stops or is discarded, so those never
    /// overlap.
    lifecycle: tokio::sync::Mutex<()>,
    state: Mutex<State>,
    /// What the windows see; sent by `edit` under the state's lock.
    session: Store<MeetingSession>,
}

impl Meetings {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lifecycle: tokio::sync::Mutex::default(),
            state: Mutex::default(),
            session: Store::new(MeetingSession::default()),
        }
    }

    /// Change the state, and send the session while still holding it, so the
    /// windows see every change in order.
    fn edit<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = lock_recovering(&self.state);
        let out = change(&mut state);
        let session = state.session();
        self.session.set(|shown| *shown = session);
        out
    }

    pub fn audio_path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    /// Where a meeting's audio is, if it was kept and is still on disk.
    pub fn saved_audio(&self, file: Option<&str>) -> Option<PathBuf> {
        file.map(|file| self.audio_path(file))
            .filter(|path| path.exists())
    }

    /// A dictation started: cut the processing's model load or chunk, which it
    /// redoes afterwards.
    pub fn yield_to_dictation(&self) {
        if let Some(running) = &lock_recovering(&self.state).running {
            running.canceller.cancel();
        }
    }

    /// Stop `id`'s processing: a running one reports its own end, a queued one
    /// is dropped, which is true here.
    fn cancel_work(&self, id: i64) -> bool {
        self.edit(|state| match &state.running {
            Some(running) if running.view.id == id => {
                if running.stop.cancel() {
                    running.canceller.cancel();
                }
                false
            }
            _ => state
                .queue
                .iter()
                .position(|queued| *queued == id)
                .and_then(|at| state.queue.remove(at))
                .is_some(),
        })
    }

    fn live_id(&self) -> Option<i64> {
        lock_recovering(&self.state)
            .live
            .as_ref()
            .map(|live| live.view.id)
    }
}

fn wav_name(id: i64) -> String {
    format!("{id}.wav")
}

fn duration_ms(samples: u64) -> i64 {
    i64::try_from(samples * 1000 / u64::from(wav::SAMPLE_RATE)).unwrap_or(i64::MAX)
}

async fn repository(app: &AppHandle) -> Result<MeetingRepository, DbUnavailable> {
    let pool = app.state::<Database>().pool().await?;
    Ok(MeetingRepository::new(pool))
}

/// Delete a meeting's audio file; one already gone counts as deleted.
fn remove_audio(app: &AppHandle, file: &str) {
    let path = app.state::<Meetings>().audio_path(file);
    if let Err(e) = std::fs::remove_file(&path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::warn!("could not delete {}: {e}", path.display());
        }
    }
}

/// Delete a meeting and its audio.
async fn erase(app: &AppHandle, repo: &MeetingRepository, id: i64) {
    let file = match repo.delete(id).await {
        Ok(file) => file.flatten(),
        Err(e) => {
            log::warn!("could not delete meeting {id}: {e}");
            None
        }
    };
    remove_audio(app, &file.unwrap_or_else(|| wav_name(id)));
}

/// Refuse while the speech model or the diarizer that processing uses isn't
/// on disk, with what to download.
fn models_on_disk(settings: &Settings, library: &ModelLibrary) -> Result<(), String> {
    if !library.is_downloaded(settings.active_model()) {
        return Err("Download a speech model first.".to_string());
    }
    let diarizer = settings.diarizer();
    if !library.is_downloaded(diarizer) {
        return Err(format!("Download {} first.", diarizer.display_name));
    }
    Ok(())
}

fn require_models(app: &AppHandle) -> Result<(), MeetingError> {
    models_on_disk(&app.state::<Settings>(), &app.state::<ModelLibrary>())
        .map_err(MeetingError::ModelMissing)
}

/// Start recording a meeting with the saved microphone, and the computer's
/// sound when the setting asks for it.
pub async fn start(app: &AppHandle) -> Result<i64, MeetingError> {
    let meetings = app.state::<Meetings>();
    let _lifecycle = meetings.lifecycle.lock().await;
    if meetings.live_id().is_some() {
        return Err(MeetingError::AlreadyRecording);
    }
    require_models(app)?;
    let settings = app.state::<Settings>();
    let mic = settings.input_device();
    let system_audio = settings.meetings().system_audio;
    let repo = repository(app).await?;
    let id = repo
        .create(NewMeeting {
            title: chrono::Local::now()
                .format("Meeting \u{b7} %b %-d")
                .to_string(),
            source: MeetingSource::Live,
            status: MeetingStatus::Recording,
            duration_ms: 0,
            audio_file: None,
        })
        .await?
        .id;
    let handle = app.clone();
    let begun = tauri::async_runtime::spawn_blocking(move || {
        begin(&handle, id, mic.as_deref(), system_audio)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match begun {
        Ok(live) => {
            meetings.edit(|state| state.live = Some(live));
            Ok(id)
        }
        Err(message) => {
            erase(app, &repo, id).await;
            Err(MeetingError::Failed(message))
        }
    }
}

/// Open the streams and the file, and start writing what they send.
fn begin(app: &AppHandle, id: i64, mic: Option<&str>, system_audio: bool) -> Result<Live, String> {
    let dir = &app.state::<Meetings>().dir;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = Appender::create(&dir.join(wav_name(id)))?;
    let (events, audio) = mpsc::channel();
    let publisher = app.clone();
    let writer = thread::Builder::new()
        .name("meeting-writer".into())
        .spawn(move || write(&publisher, id, &audio, file))
        .map_err(|e| e.to_string())?;
    match MeetingCapture::start(mic, system_audio, events) {
        Ok(capture) => Ok(Live {
            view: LiveMeeting {
                id,
                elapsed_ms: 0,
                level: 0.0,
                system_audio,
            },
            capture,
            writer,
        }),
        Err(message) => {
            // The file is closed once the writer sees the channel end.
            let _ = writer.join();
            Err(message)
        }
    }
}

/// Append what a capture sends to the file until it ends, telling the windows
/// the time and level as it goes. When the file can't take more, the
/// microphone stops, or the meeting reaches the longest length, it has the
/// recording stopped as if the user had, keeping what the file holds.
fn write(app: &AppHandle, id: i64, audio: &mpsc::Receiver<CaptureEvent>, mut file: Appender) {
    let limit = u64::from(wav::SAMPLE_RATE) * MAX_LENGTH.as_secs();
    let mut written = 0;
    let mut unreported = 0;
    let mut peak = 0.0_f32;
    // Stopping is under way; the capture still sends until it ends.
    let mut ending = false;
    for event in audio {
        match event {
            CaptureEvent::Audio(samples) => {
                if ending {
                    continue;
                }
                if let Err(e) = file.append(&samples) {
                    log::warn!("meeting {id} could not be written: {e}");
                    end_early(
                        app,
                        id,
                        "The recording couldn't be saved any further, so it stopped. What was recorded is kept.",
                    );
                    ending = true;
                    continue;
                }
                written += samples.len() as u64;
                unreported += samples.len();
                peak = samples
                    .iter()
                    .fold(peak, |peak, sample| peak.max(sample.abs()));
                if unreported >= REPORT_EVERY {
                    let (elapsed_ms, level) = (duration_ms(written), peak);
                    app.state::<Meetings>().edit(|state| {
                        if let Some(live) = state.live.as_mut().filter(|l| l.view.id == id) {
                            live.view.elapsed_ms = elapsed_ms;
                            live.view.level = level;
                        }
                    });
                    unreported = 0;
                    peak = 0.0;
                }
                if written >= limit {
                    log::info!("meeting {id} reached the longest length; stopping it");
                    end_early(
                        app,
                        id,
                        &format!(
                            "The meeting reached {} hours, so the recording stopped.",
                            MAX_LENGTH.as_secs() / 3600
                        ),
                    );
                    ending = true;
                }
            }
            CaptureEvent::Failed {
                source: AudioSource::Mic,
                message,
            } => {
                log::warn!("the microphone stopped during meeting {id}: {message}");
                if !ending {
                    end_early(
                        app,
                        id,
                        "The microphone stopped, so the recording did too. What was recorded is kept.",
                    );
                    ending = true;
                }
            }
            // The rest of the meeting is still on the microphone.
            CaptureEvent::Failed {
                source: AudioSource::System,
                message,
            } => log::warn!("the computer's sound stopped during meeting {id}: {message}"),
        }
    }
    if let Err(e) = file.finish() {
        log::warn!("meeting {id}'s recording didn't finish cleanly: {e}");
    }
}

/// Stop meeting `id`'s recording from its writer, and tell the windows why.
/// Nothing when the user stopped it first.
fn end_early(app: &AppHandle, id: i64, why: &str) {
    let app = app.clone();
    let why = why.to_string();
    tauri::async_runtime::spawn(async move {
        match finish(&app, Some(id)).await {
            Err(MeetingError::NotRecording) => return,
            Err(e) => log::warn!("could not stop meeting {id}: {e:?}"),
            Ok(()) => {}
        }
        let _ = MeetingRecordingEnded(why).emit(&app);
    });
}

/// End a recording and wait for its audio to be written.
fn end(live: Live) {
    live.capture.stop();
    if live.writer.join().is_err() {
        log::error!("the meeting writer panicked");
    }
}

/// Stop the recording and queue it for processing.
pub async fn stop(app: &AppHandle) -> Result<(), MeetingError> {
    finish(app, None).await
}

/// Stop the recording, when it is meeting `only` if one is given, and queue
/// what it kept.
async fn finish(app: &AppHandle, only: Option<i64>) -> Result<(), MeetingError> {
    let meetings = app.state::<Meetings>();
    let _lifecycle = meetings.lifecycle.lock().await;
    let repo = repository(app).await?;
    let live = meetings
        .edit(|state| {
            state
                .live
                .take_if(|live| only.is_none_or(|id| live.view.id == id))
        })
        .ok_or(MeetingError::NotRecording)?;
    let id = live.view.id;
    // A writer that failed or panicked still left a file that holds what it wrote.
    let _ = tauri::async_runtime::spawn_blocking(move || end(live)).await;
    if kept(app, &repo, id).await? {
        enqueue(app, id);
        Ok(())
    } else {
        erase(app, &repo, id).await;
        Err(MeetingError::Failed("Nothing was recorded.".to_string()))
    }
}

/// Record on meeting `id` what its file holds, by the header every write
/// updates, so however the recording ended it keeps what was written. False
/// when the file holds nothing.
async fn kept(app: &AppHandle, repo: &MeetingRepository, id: i64) -> Result<bool, MeetingError> {
    let file = wav_name(id);
    let samples = wav::samples_in(&app.state::<Meetings>().audio_path(&file)).unwrap_or_else(|e| {
        log::warn!("could not read the recording of meeting {id}: {e}");
        0
    });
    if samples == 0 {
        return Ok(false);
    }
    repo.set_recorded(id, duration_ms(samples), &file).await?;
    Ok(true)
}

/// Stop the recording and delete it.
pub async fn discard(app: &AppHandle) -> Result<(), MeetingError> {
    let meetings = app.state::<Meetings>();
    let _lifecycle = meetings.lifecycle.lock().await;
    let repo = repository(app).await?;
    let live = meetings
        .edit(|state| state.live.take())
        .ok_or(MeetingError::NotRecording)?;
    let id = live.view.id;
    // Whatever it recorded is deleted next.
    let _ = tauri::async_runtime::spawn_blocking(move || end(live)).await;
    erase(app, &repo, id).await;
    Ok(())
}

/// Add an audio file as a meeting and queue it for processing.
pub async fn import(app: &AppHandle, path: &Path) -> Result<i64, MeetingError> {
    require_models(app)?;
    let samples = {
        let path = path.to_path_buf();
        tauri::async_runtime::spawn_blocking(move || {
            crate::audio::file::decode_16k(&path, MAX_LENGTH)
        })
        .await
        .map_err(|e| {
            log::error!("audio file decode died: {e}");
            MeetingError::Failed("Couldn't read that file.".to_string())
        })?
        .map_err(MeetingError::Invalid)?
    };
    if samples.is_empty() {
        return Err(MeetingError::Invalid("That file has no audio.".to_string()));
    }
    let repo = repository(app).await?;
    let duration_ms = duration_ms(samples.len() as u64);
    let id = repo
        .create(NewMeeting {
            title: path
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            source: MeetingSource::File,
            status: MeetingStatus::Queued,
            duration_ms,
            audio_file: None,
        })
        .await?
        .id;
    let handle = app.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let dir = &handle.state::<Meetings>().dir;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut file = Appender::create(&dir.join(wav_name(id)))?;
        file.append(&samples)?;
        file.finish().map(drop)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    if let Err(message) = saved {
        log::warn!("could not keep the audio of meeting {id}: {message}");
        erase(app, &repo, id).await;
        return Err(MeetingError::Failed(
            "Couldn't save that file's audio.".to_string(),
        ));
    }
    repo.set_recorded(id, duration_ms, &wav_name(id)).await?;
    enqueue(app, id);
    Ok(id)
}

/// Queue a failed meeting to be processed again.
pub async fn retry(app: &AppHandle, id: i64) -> Result<(), MeetingError> {
    require_models(app)?;
    let repo = repository(app).await?;
    let meeting = repo.get(id).await?.ok_or(MeetingError::NotFound)?;
    if meeting.status != MeetingStatus::Failed {
        return Err(MeetingError::Invalid(
            "Only a meeting that failed can be processed again.".to_string(),
        ));
    }
    let audio = app
        .state::<Meetings>()
        .saved_audio(meeting.audio_file.as_deref());
    if audio.is_none() {
        return Err(MeetingError::Invalid(
            "This meeting's audio is no longer saved.".to_string(),
        ));
    }
    repo.set_status(id, MeetingStatus::Queued).await?;
    enqueue(app, id);
    Ok(())
}

/// Stop meeting `id`'s processing, queued or running. The meeting stays, as
/// failed, so it can be processed again.
pub async fn cancel(app: &AppHandle, id: i64) -> Result<(), MeetingError> {
    if app.state::<Meetings>().cancel_work(id) {
        repository(app).await?.fail(id, process::CANCELLED).await?;
    }
    Ok(())
}

/// Delete a meeting, its audio, and any processing of it.
pub async fn delete(app: &AppHandle, id: i64) -> Result<(), MeetingError> {
    let meetings = app.state::<Meetings>();
    if meetings.live_id() == Some(id) {
        return Err(MeetingError::StillRecording);
    }
    meetings.cancel_work(id);
    let repo = repository(app).await?;
    let file = repo.delete(id).await?.ok_or(MeetingError::NotFound)?;
    remove_audio(app, &file.unwrap_or_else(|| wav_name(id)));
    Ok(())
}

/// Pick up what a quit interrupted. A recording keeps whatever of its audio
/// was written and is queued; a meeting that was queued or being processed is
/// queued again.
pub async fn resume(app: &AppHandle) -> Result<(), MeetingError> {
    let repo = repository(app).await?;
    for meeting in repo.unfinished().await? {
        if app.state::<Meetings>().live_id() == Some(meeting.id) {
            continue;
        }
        match recovered(app, &repo, &meeting).await {
            Ok(true) => enqueue(app, meeting.id),
            Ok(false) => {}
            Err(e) => log::warn!("could not resume meeting {}: {e:?}", meeting.id),
        }
    }
    Ok(())
}

/// Whether `meeting` can be queued, after making its row say what its file
/// holds.
async fn recovered(
    app: &AppHandle,
    repo: &MeetingRepository,
    meeting: &Meeting,
) -> Result<bool, MeetingError> {
    if meeting.status != MeetingStatus::Recording {
        repo.set_status(meeting.id, MeetingStatus::Queued).await?;
        return Ok(true);
    }
    if kept(app, repo, meeting.id).await? {
        return Ok(true);
    }
    repo.fail(meeting.id, "The recording was lost.").await?;
    remove_audio(app, &wav_name(meeting.id));
    Ok(false)
}

/// Queue meeting `id` for processing, and start the thread that takes the
/// queue's meetings if none is running. Nothing when it is already queued.
fn enqueue(app: &AppHandle, id: i64) {
    let start = app.state::<Meetings>().edit(|state| {
        if state.has(id) {
            return false;
        }
        state.queue.push_back(id);
        !std::mem::replace(&mut state.working, true)
    });
    if start {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || process::work(&app));
    }
}
