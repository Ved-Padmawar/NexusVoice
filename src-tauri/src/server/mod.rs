//! The server that transcribes in place of this PC, when the user chose one:
//! the connection to it, its models, and the dictations it decodes. It is
//! another copy of this app, sharing its transcription through `host`.

pub mod dictation;
pub mod protocol;
mod socket;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use futures_util::{stream, SinkExt, StreamExt};
use serde::Serialize;
use specta::Type;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::{mpsc as async_mpsc, oneshot, Notify};
use tokio::time::{sleep_until, timeout, Instant};
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_util::sync::CancellationToken;

use crate::bridge::events::LanguageReset;
use crate::mirror::{self, Committed, Patch, Slice, Store};
use crate::models::cache::EngineCache;
use crate::models::catalog::{self, ModelEntry};
use crate::models::decode::Outcome;
use crate::models::library::{Download, DownloadedModel};
use crate::session::Recorder;
use crate::settings::server::SavedServer;
use crate::settings::Settings;
use crate::sync::lock_recovering;

use dictation::{Answer, Dictation, Heard};
use protocol::{ClientMessage, ServerMessage, ServerState};

pub use protocol::ModelAction;

/// The wait before connecting again, doubled after every failure.
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// Frames written at once at most, so a long recording can't hold up the pings.
const MAX_BATCH: usize = 64;
/// Silent this long, a connection is dead: the server pings every 15 s.
const SERVER_TIMEOUT: Duration = Duration::from_secs(45);
/// How long audio already recorded waits for a lost connection to come back.
const RECONNECT_WAIT: Duration = Duration::from_secs(10);
const RECONNECT_POLL: Duration = Duration::from_millis(100);

const OFFLINE: &str = "Can't reach your server. Check that it's running.";
const LOST: &str = "The connection to your server was lost.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Link {
    /// This PC transcribes.
    Off,
    Connecting,
    Online,
    /// Tried again and again.
    Offline {
        message: String,
    },
}

/// The server as the windows see it, in the shapes of this PC's models, so one
/// screen shows either.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// The saved server this is about; `None` while this PC transcribes.
    pub id: Option<u32>,
    pub link: Link,
    /// Catalog id of the model it transcribes with.
    pub selected: Option<String>,
    pub models: Vec<DownloadedModel>,
    pub downloads: Vec<Download>,
}

impl ServerStatus {
    fn new(id: Option<u32>, link: Link) -> Self {
        Self {
            id,
            link,
            selected: None,
            models: Vec::new(),
            downloads: Vec::new(),
        }
    }

    /// Models this version of the app doesn't know are left out.
    fn online(id: u32, mut state: ServerState) -> Self {
        state
            .models
            .retain(|model| catalog::find(&model.variant).is_some());
        state
            .downloads
            .retain(|download| catalog::find(&download.id).is_some());
        Self {
            id: Some(id),
            link: Link::Online,
            selected: state.selected,
            models: state.models,
            downloads: state.downloads,
        }
    }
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
    /// Somebody wants to dictate: connect again without waiting.
    wanted: Notify,
    /// Numbers requests and dictations, across connections.
    next_id: AtomicU32,
}

impl Server {
    pub fn new() -> Self {
        Self {
            status: Store::new(ServerStatus::new(None, Link::Off)),
            connection: Mutex::default(),
            following: Mutex::default(),
            wanted: Notify::new(),
            next_id: AtomicU32::new(1),
        }
    }

    /// Whether a server at `address` answers and accepts `api_key`. Returns
    /// what its computer is called.
    pub async fn check(address: &str, api_key: Option<&str>) -> Result<String, String> {
        socket::open(address, api_key).await.map(|(_, name)| name)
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
            app.state::<Recorder>().until_idle().await;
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
        let Some((server, api_key)) = access else {
            self.status
                .set(|status| *status = ServerStatus::new(None, Link::Off));
            EngineCache::warm(app);
            return;
        };
        self.status
            .set(|status| *status = ServerStatus::new(Some(server.id), Link::Connecting));
        app.state::<EngineCache>().unload();
        let mut retry = FIRST_RETRY;
        loop {
            let ended = self.stay_connected(app, &server, api_key.as_deref()).await;
            log::info!("not connected to the server: {ended}");
            if lock_recovering(&self.connection).take().is_some() {
                retry = FIRST_RETRY;
            }
            self.status.set(|status| {
                status.link = Link::Offline { message: ended };
                status.downloads.clear();
            });
            let _ = timeout(retry, self.wanted.notified()).await;
            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    /// Connect, and carry messages both ways until the connection ends.
    /// Returns why it did.
    async fn stay_connected(
        &self,
        app: &AppHandle,
        server: &SavedServer,
        api_key: Option<&str>,
    ) -> String {
        let socket = match socket::open(&server.address, api_key).await {
            Ok((socket, _)) => socket,
            Err(message) => return message,
        };
        log::info!("connected to the server");
        let (mut sink, mut incoming) = socket.split();
        let (outbox, mut outgoing) = async_mpsc::unbounded_channel();
        *lock_recovering(&self.connection) = Some(Connection {
            outbox,
            dictations: HashMap::new(),
            requests: HashMap::new(),
        });
        let mut frames = Vec::new();
        let mut dead_at = Instant::now() + SERVER_TIMEOUT;
        loop {
            tokio::select! {
                received = incoming.next() => {
                    dead_at = Instant::now() + SERVER_TIMEOUT;
                    match received {
                        Some(Ok(Frame::Text(json))) => match serde_json::from_str(&json) {
                            Ok(message) => self.receive(app, server.id, message),
                            Err(e) => log::warn!("the server sent something unknown: {e}"),
                        },
                        Some(Ok(Frame::Close(_)) | Err(_)) | None => return LOST.to_string(),
                        Some(Ok(_)) => {}
                    }
                }
                1.. = outgoing.recv_many(&mut frames, MAX_BATCH) => {
                    // One write for all of them: audio comes five packets at a time.
                    let mut batch = stream::iter(frames.drain(..).map(Ok));
                    if !matches!(timeout(SERVER_TIMEOUT, sink.send_all(&mut batch)).await, Ok(Ok(()))) {
                        return LOST.to_string();
                    }
                }
                () = sleep_until(dead_at) => return LOST.to_string(),
            }
        }
    }

    fn receive(&self, app: &AppHandle, server: u32, message: ServerMessage) {
        match message {
            ServerMessage::State(state) => self.show(app, server, state),
            ServerMessage::Partial {
                id,
                kept,
                committed,
                tentative,
            } => {
                if let Some(connection) = lock_recovering(&self.connection).as_ref() {
                    if let Some(dictation) = connection.dictations.get(&id) {
                        let _ = dictation.send(Heard::Partial {
                            kept,
                            committed,
                            tentative,
                        });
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
                Ok(Outcome {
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
    fn show(&self, app: &AppHandle, server: u32, state: ServerState) {
        let settings = app.state::<Settings>();
        let selected = state.selected.clone();
        let saved = mirror::atomic(|| {
            self.status
                .set(|status| *status = ServerStatus::online(server, state));
            settings.follow_server_model(server, selected)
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

    pub fn status(&self) -> ServerStatus {
        self.status.read(ServerStatus::clone)
    }

    /// Whether the server with `id`, once chosen, has yet to answer or fail to.
    pub fn is_connecting(&self, id: u32) -> bool {
        self.status
            .read(|status| status.id != Some(id) || matches!(status.link, Link::Connecting))
    }

    /// Whether a dictation can start now, or why not, in words for the user.
    pub fn ready(&self) -> Result<(), String> {
        self.status.read(|status| match &status.link {
            Link::Online if status.selected.is_none() => {
                Err("Your server has no model yet. Choose one in Settings.".to_string())
            }
            Link::Online => Ok(()),
            _ => {
                self.wanted.notify_one();
                Err(OFFLINE.to_string())
            }
        })
    }

    /// Begin a dictation in the saved `language`, spoken `live` or already
    /// recorded.
    pub fn start(&self, language: Option<&str>, live: bool) -> Result<Dictation<'_>, String> {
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
                live,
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
        self.wanted.notify_one();
        while lock_recovering(&self.connection).is_none()
            && Instant::now() < deadline
            && !cancelled()
        {
            std::thread::sleep(RECONNECT_POLL);
        }
        let mut dictation = self.start(language, false)?;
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
