//! The self-hosted server that transcribes in place of this PC, when the user
//! chose one: the connection to it, its models, and the dictations it decodes.
//! The program it talks to lives in `server/` at the root of the repository.

pub mod dictation;
mod protocol;
mod socket;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use specta::Type;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::{mpsc as async_mpsc, oneshot};
use tokio::time::{sleep, sleep_until, timeout, Instant};
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_util::sync::CancellationToken;

use crate::bridge::events::LanguageReset;
use crate::mirror::{self, Committed, Patch, Slice, Store};
use crate::models::cache::EngineCache;
use crate::models::catalog::{self, ModelEntry};
use crate::models::library::{Download, DownloadStatus, DownloadedModel};
use crate::session::recorder::RecordingStatus;
use crate::session::Recorder;
use crate::settings::Settings;
use crate::sync::lock_recovering;

use dictation::{Answer, Dictation, Heard, Transcript};
use protocol::{ClientMessage, EngineStatus, ModelStatus, RemoteModel, ServerMessage, ServerState};

pub use protocol::ModelAction;

const RETRY_EVERY: Duration = Duration::from_secs(3);
/// Silent this long, a connection is dead: the server pings every 15 s.
const SERVER_TIMEOUT: Duration = Duration::from_secs(45);
/// How long audio already recorded waits for a lost connection to come back.
const RECONNECT_WAIT: Duration = Duration::from_secs(10);
/// How often a switch waiting on a recording looks again.
const RECORDING_POLL: Duration = Duration::from_millis(250);
const RECONNECT_POLL: Duration = Duration::from_millis(100);

const OFFLINE: &str = "Can't reach your server. Check that it's running.";
const LOST: &str = "The connection to your server was lost.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Link {
    /// This PC transcribes.
    Off,
    Connecting,
    Online {
        /// The server's release.
        version: String,
    },
    /// Tried again every few seconds.
    Offline {
        message: String,
    },
}

/// The server as the windows see it. Its models take the shapes of this PC's,
/// so one screen shows either.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub link: Link,
    pub engine: EngineStatus,
    /// Catalog id of the model it transcribes with.
    pub selected: Option<String>,
    pub models: Vec<DownloadedModel>,
    pub downloads: Vec<Download>,
}

impl ServerStatus {
    fn new(link: Link) -> Self {
        Self {
            link,
            engine: EngineStatus::Idle,
            selected: None,
            models: Vec::new(),
            downloads: Vec::new(),
        }
    }

    /// Models this version of the app doesn't know are left out.
    fn online(version: String, state: &ServerState) -> Self {
        let known = || {
            state
                .models
                .iter()
                .filter_map(|model| Some((catalog::find(&model.id)?, model)))
        };
        Self {
            link: Link::Online { version },
            engine: state.engine.clone(),
            selected: state.selected.clone(),
            models: known()
                .filter(|(_, model)| model.status == ModelStatus::Downloaded)
                .map(|(entry, _)| DownloadedModel::of(entry, entry.size_bytes))
                .collect(),
            downloads: known().filter_map(|(_, model)| download(model)).collect(),
        }
    }
}

fn download(model: &RemoteModel) -> Option<Download> {
    let (status, progress, error) = match &model.status {
        ModelStatus::Downloading { percent } => (DownloadStatus::Running, *percent, None),
        ModelStatus::DownloadFailed { message } => {
            (DownloadStatus::Error, 0, Some(message.clone()))
        }
        ModelStatus::Absent | ModelStatus::Downloaded => return None,
    };
    Some(Download {
        id: model.id.clone(),
        status,
        progress,
        error,
    })
}

impl Slice for ServerStatus {
    fn patch(&self) -> Patch {
        Patch::Server(self.clone())
    }
}

/// An open connection. Dropping it ends every wait on it.
struct Connection {
    outbox: async_mpsc::UnboundedSender<Frame>,
    dictations: HashMap<u32, mpsc::Sender<Heard>>,
    requests: HashMap<u32, oneshot::Sender<Result<(), String>>>,
}

/// The task that follows the settings until it is stopped.
struct Following {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

pub struct Server {
    status: Store<ServerStatus>,
    connection: Mutex<Option<Connection>>,
    following: Mutex<Option<Following>>,
    /// Numbers requests and dictations, across connections.
    next_id: AtomicU32,
}

impl Server {
    pub fn new() -> Self {
        Self {
            status: Store::new(ServerStatus::new(Link::Off)),
            connection: Mutex::default(),
            following: Mutex::default(),
            next_id: AtomicU32::new(1),
        }
    }

    /// Whether a server at `address` answers and accepts `api_key`.
    pub async fn check(address: &str, api_key: &str) -> Result<(), String> {
        socket::open(address, api_key).await.map(|_| ())
    }

    /// Transcribe where the settings say: load this PC's model, or free it and
    /// stay connected to the server. A recording in progress ends first, on
    /// what it started with.
    pub fn follow_settings(app: &AppHandle) {
        let server = app.state::<Self>();
        let mut following = lock_recovering(&server.following);
        let previous = following.take();
        let stop = CancellationToken::new();
        let (app, stopped) = (app.clone(), stop.clone());
        let task = tauri::async_runtime::spawn(async move {
            while app.state::<Recorder>().status() != RecordingStatus::Idle {
                sleep(RECORDING_POLL).await;
            }
            if let Some(previous) = previous {
                previous.stop.cancel();
                let _ = previous.task.await;
            }
            stopped
                .run_until_cancelled(app.state::<Self>().follow(&app))
                .await;
        });
        *following = Some(Following { stop, task });
    }

    async fn follow(&self, app: &AppHandle) {
        *lock_recovering(&self.connection) = None;
        let handle = app.clone();
        let access = tauri::async_runtime::spawn_blocking(move || {
            handle.state::<Settings>().server_access()
        })
        .await
        .unwrap_or_default();
        let Some((address, api_key)) = access else {
            self.status
                .set(|status| *status = ServerStatus::new(Link::Off));
            EngineCache::warm(app);
            return;
        };
        self.status
            .set(|status| *status = ServerStatus::new(Link::Connecting));
        app.state::<EngineCache>().unload();
        loop {
            let ended = self.stay_connected(app, &address, &api_key).await;
            log::info!("not connected to the server: {ended}");
            *lock_recovering(&self.connection) = None;
            self.status.set(|status| {
                status.link = Link::Offline { message: ended };
                status.downloads.clear();
            });
            sleep(RETRY_EVERY).await;
        }
    }

    /// Connect, and carry messages both ways until the connection ends.
    /// Returns why it did.
    async fn stay_connected(&self, app: &AppHandle, address: &str, api_key: &str) -> String {
        let (socket, version) = match socket::open(address, api_key).await {
            Ok(opened) => opened,
            Err(message) => return message,
        };
        log::info!("connected to the server, version {version}");
        let (mut sink, mut stream) = socket.split();
        let (outbox, mut outgoing) = async_mpsc::unbounded_channel();
        *lock_recovering(&self.connection) = Some(Connection {
            outbox,
            dictations: HashMap::new(),
            requests: HashMap::new(),
        });
        let mut dead_at = Instant::now() + SERVER_TIMEOUT;
        loop {
            tokio::select! {
                received = stream.next() => {
                    dead_at = Instant::now() + SERVER_TIMEOUT;
                    match received {
                        Some(Ok(Frame::Text(json))) => match serde_json::from_str(&json) {
                            Ok(message) => self.receive(app, &version, message),
                            Err(e) => log::warn!("the server sent something unknown: {e}"),
                        },
                        Some(Ok(Frame::Close(_)) | Err(_)) | None => return LOST.to_string(),
                        Some(Ok(_)) => {}
                    }
                }
                Some(frame) = outgoing.recv() => {
                    if !matches!(timeout(SERVER_TIMEOUT, sink.send(frame)).await, Ok(Ok(()))) {
                        return LOST.to_string();
                    }
                }
                () = sleep_until(dead_at) => return LOST.to_string(),
            }
        }
    }

    fn receive(&self, app: &AppHandle, version: &str, message: ServerMessage) {
        match message {
            ServerMessage::State(state) => self.show(app, version, &state),
            ServerMessage::Partial {
                id,
                committed,
                tentative,
            } => {
                if let Some(connection) = lock_recovering(&self.connection).as_ref() {
                    if let Some(dictation) = connection.dictations.get(&id) {
                        let _ = dictation.send(Heard::Partial(committed, tentative));
                    }
                }
            }
            ServerMessage::Transcript {
                id,
                text,
                complete,
                heard_speech,
                language,
            } => self.answer(
                id,
                Ok(Transcript {
                    text,
                    complete,
                    heard_speech,
                    language,
                }),
            ),
            ServerMessage::DictationFailed { id, message } => self.answer(id, Err(message)),
            ServerMessage::Done { id } => self.settle(id, Ok(())),
            ServerMessage::Refused { id, message } => self.settle(id, Err(message)),
            ServerMessage::Hello { .. } => {}
        }
    }

    /// Publish the server's state in one commit with the model it switched to.
    fn show(&self, app: &AppHandle, version: &str, state: &ServerState) {
        let settings = app.state::<Settings>();
        let selected = state.selected.clone();
        let saved = mirror::atomic(|| {
            self.status
                .set(|status| *status = ServerStatus::online(version.to_string(), state));
            settings.follow_server_model(selected)
        });
        match saved {
            Ok(reset) => announce_language(app, reset),
            Err(e) => log::error!("could not save the server's model: {e}"),
        }
    }

    fn answer(&self, id: u32, answer: Answer) {
        let waiting = lock_recovering(&self.connection)
            .as_mut()
            .and_then(|connection| connection.dictations.remove(&id));
        if let Some(dictation) = waiting {
            let _ = dictation.send(Heard::Answer(answer));
        }
    }

    fn settle(&self, id: u32, result: Result<(), String>) {
        let waiting = lock_recovering(&self.connection)
            .as_mut()
            .and_then(|connection| connection.requests.remove(&id));
        if let Some(request) = waiting {
            let _ = request.send(result);
        }
    }

    /// Queue a frame. Without a connection it is dropped: whoever waits on the
    /// answer hears that the connection is gone.
    fn send(&self, frame: Frame) {
        if let Some(connection) = lock_recovering(&self.connection).as_ref() {
            let _ = connection.outbox.send(frame);
        }
    }

    fn tell(&self, message: &ClientMessage) {
        self.send(frame_of(message));
    }

    /// Change one of the server's models. Returns the revision that shows it.
    pub async fn change_model(
        &self,
        entry: &ModelEntry,
        action: ModelAction,
    ) -> Result<Committed, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (settled, result) = oneshot::channel();
        {
            let mut connection = lock_recovering(&self.connection);
            let connection = connection.as_mut().ok_or(OFFLINE)?;
            connection.requests.insert(id, settled);
            let _ = connection.outbox.send(frame_of(&ClientMessage::Model {
                id,
                model: entry.id.clone(),
                action,
            }));
        }
        result.await.map_err(|_| LOST.to_string())??;
        Ok(self.status.committed())
    }

    /// Whether a dictation can start now, or why not, in words for the user.
    pub fn ready(&self) -> Result<(), String> {
        self.status
            .read(|status| match (&status.link, &status.engine) {
                (Link::Online { .. }, EngineStatus::Failed { message }) => Err(message.clone()),
                (Link::Online { .. }, _) if status.selected.is_none() => {
                    Err("Your server has no model yet. Choose one in Settings.".to_string())
                }
                (Link::Online { .. }, _) => Ok(()),
                _ => Err(OFFLINE.to_string()),
            })
    }

    /// Begin a dictation in the saved `language`.
    pub fn start(&self, language: Option<&str>) -> Result<Dictation<'_>, String> {
        let opus = dictation::encoder()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, heard) = mpsc::channel();
        {
            let mut connection = lock_recovering(&self.connection);
            let connection = connection.as_mut().ok_or(OFFLINE)?;
            connection.dictations.insert(id, sender);
            let _ = connection.outbox.send(frame_of(&ClientMessage::Start {
                id,
                language: language.map(str::to_string),
            }));
        }
        Ok(Dictation::new(self, id, heard, opus))
    }

    /// Transcribe 16 kHz audio already recorded, waiting out a short loss of
    /// the connection. Blocks until the answer, or until `cancelled`.
    pub fn transcribe(
        &self,
        samples_16k: &[f32],
        language: Option<&str>,
        cancelled: impl Fn() -> bool,
    ) -> Answer {
        let deadline = Instant::now() + RECONNECT_WAIT;
        while lock_recovering(&self.connection).is_none()
            && Instant::now() < deadline
            && !cancelled()
        {
            std::thread::sleep(RECONNECT_POLL);
        }
        let mut dictation = self.start(language)?;
        dictation.push(samples_16k)?;
        dictation.finish(cancelled)
    }

    /// Give up on a dictation, unless it was answered.
    fn cancel(&self, id: u32) {
        if let Some(connection) = lock_recovering(&self.connection).as_mut() {
            if connection.dictations.remove(&id).is_some() {
                let _ = connection
                    .outbox
                    .send(frame_of(&ClientMessage::Cancel { id }));
            }
        }
    }
}

fn frame_of(message: &ClientMessage) -> Frame {
    Frame::text(serde_json::to_string(message).expect("client messages serialize"))
}

/// Tell the engine and the user when a new model `reset` the saved language,
/// which it doesn't speak.
pub fn announce_language(app: &AppHandle, reset: bool) {
    if reset {
        app.state::<EngineCache>()
            .apply_language(&app.state::<Settings>());
        let _ = LanguageReset.emit(app);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/server/mod.rs"]
mod tests;
