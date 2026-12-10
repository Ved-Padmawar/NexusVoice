//! Meetings: recorded live (the microphone, and the computer's sound when
//! asked) or imported from a file. A recording streams into a WAV as it goes.
//! Once it ends, the meeting is queued for processing: transcribed, labelled
//! with its speakers, optionally summarized, and saved. The queue runs one
//! meeting at a time, on the machinery History's jobs use (`jobs::Work`).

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

use crate::audio::meeting_capture::{AudioSource, CaptureEvent, MeetingCapture};
use crate::data::repositories::meeting::{MeetingRepository, NewMeeting};
use crate::data::rows::meeting::{Meeting, MeetingSource, MeetingStatus};
use crate::data::Database;
use crate::engine::Canceller;
use crate::jobs::Stop;
use crate::mirror::{Patch, Slice, Store};
use crate::recordings::wav::{self, Appender};
use crate::settings::Settings;
use crate::sync::lock_recovering;

/// The longest file an import takes; its decoded samples are held in memory.
const MAX_IMPORT: Duration = Duration::from_hours(2);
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
    /// The user's file or choice is what's wrong.
    Invalid(String),
    Failed(String),
}

impl From<sqlx::Error> for MeetingError {
    fn from(e: sqlx::Error) -> Self {
        log::warn!("meetings database operation failed: {e}");
        Self::Failed("Couldn't reach your meetings. Try again in a moment.".to_string())
    }
}

struct Live {
    view: LiveMeeting,
    capture: MeetingCapture,
    /// Writes the audio to its file; ends with the samples written.
    writer: JoinHandle<Result<u64, String>>,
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

async fn repository(app: &AppHandle) -> Result<MeetingRepository, MeetingError> {
    let pool = app
        .state::<Database>()
        .pool()
        .await
        .map_err(|e| MeetingError::Failed(e.0))?;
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

/// Start recording a meeting with the saved microphone, and the computer's
/// sound when the setting asks for it.
pub async fn start(app: &AppHandle) -> Result<i64, MeetingError> {
    let meetings = app.state::<Meetings>();
    let _lifecycle = meetings.lifecycle.lock().await;
    if meetings.live_id().is_some() {
        return Err(MeetingError::AlreadyRecording);
    }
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
/// the time and level as it goes. The samples written.
fn write(
    app: &AppHandle,
    id: i64,
    audio: &mpsc::Receiver<CaptureEvent>,
    mut file: Appender,
) -> Result<u64, String> {
    let mut written = 0;
    let mut unreported = 0;
    let mut peak = 0.0_f32;
    for event in audio {
        match event {
            CaptureEvent::Audio(samples) => {
                file.append(&samples)?;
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
            }
            CaptureEvent::Failed { source, message } => {
                let source = match source {
                    AudioSource::Mic => "microphone",
                    AudioSource::System => "computer's sound",
                };
                log::warn!("the {source} stopped during meeting {id}: {message}");
            }
        }
    }
    file.finish()
}

/// End a recording and wait for its audio to be written: the samples in the file.
fn end(live: Live) -> Result<u64, String> {
    live.capture.stop();
    live.writer
        .join()
        .unwrap_or_else(|_| Err("The recording stopped unexpectedly.".to_string()))
}

/// Stop the recording and queue it for processing.
pub async fn stop(app: &AppHandle) -> Result<(), MeetingError> {
    let meetings = app.state::<Meetings>();
    let _lifecycle = meetings.lifecycle.lock().await;
    let repo = repository(app).await?;
    let live = meetings
        .edit(|state| state.live.take())
        .ok_or(MeetingError::NotRecording)?;
    let id = live.view.id;
    let ended = tauri::async_runtime::spawn_blocking(move || end(live))
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
        .and_then(|samples| {
            if samples == 0 {
                Err("Nothing was recorded.".to_string())
            } else {
                Ok(samples)
            }
        });
    match ended {
        Ok(samples) => {
            repo.set_recorded(id, duration_ms(samples), &wav_name(id))
                .await?;
            enqueue(app, id);
            Ok(())
        }
        Err(message) => {
            erase(app, &repo, id).await;
            Err(MeetingError::Failed(message))
        }
    }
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
    let samples = {
        let path = path.to_path_buf();
        tauri::async_runtime::spawn_blocking(move || {
            crate::audio::file::decode_16k(&path, MAX_IMPORT)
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
    let repo = repository(app).await?;
    let meeting = repo.get(id).await?.ok_or(MeetingError::NotFound)?;
    if meeting.status != MeetingStatus::Failed {
        return Err(MeetingError::Invalid(
            "Only a meeting that failed can be processed again.".to_string(),
        ));
    }
    let has_audio = meeting
        .audio_file
        .as_deref()
        .is_some_and(|file| app.state::<Meetings>().audio_path(file).exists());
    if !has_audio {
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
    let file = wav_name(meeting.id);
    let path = app.state::<Meetings>().audio_path(&file);
    match wav::samples_in(&path) {
        Ok(samples) if samples > 0 => {
            repo.set_recorded(meeting.id, duration_ms(samples), &file)
                .await?;
            Ok(true)
        }
        _ => {
            repo.fail(meeting.id, "The recording was lost.").await?;
            remove_audio(app, &file);
            Ok(false)
        }
    }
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
