//! This PC as a server: transcribes for the user's other devices, on the same
//! engine and models as its own dictations. The other end is `crate::server`.

mod dictation;
mod socket;

use std::convert::Infallible;
use std::fmt::Write as _;
use std::future::{Future, IntoFuture};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::serve::ListenerExt;
use serde::Serialize;
use specta::Type;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::jobs::Jobs;
use crate::mirror::{self, Patch, Slice, Store};
use crate::models::cache::EngineCache;
use crate::models::catalog;
use crate::models::decode::Outcome;
use crate::models::library::ModelLibrary;
use crate::server::protocol::{ModelAction, ServerState};
use crate::session::Recorder;
use crate::settings::Settings;
use crate::sync::lock_recovering;

use dictation::Audio;

const PORT: u16 = 7870;
const KEY_BYTES: usize = 32;
/// How often the address shown is checked against the network.
const ADDRESS_POLL: Duration = Duration::from_secs(10);
/// How many events a slow terminal can fall behind.
const ACTIVITY_KEPT: usize = 64;

const FAILED: &str = "Transcription failed unexpectedly. Please try again.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HostStatus {
    Off,
    /// Other devices connect with these.
    On {
        address: String,
        /// `None` if they need none.
        api_key: Option<String>,
    },
    Failed {
        message: String,
    },
}

impl Slice for HostStatus {
    fn patch(&self) -> Patch {
        Patch::Host(self.clone())
    }
}

/// The endpoint while it is open.
struct Serving {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

pub struct Host {
    status: Store<HostStatus>,
    serving: Mutex<Option<Serving>>,
    /// Dictations from other devices take turns on the engine.
    turn: tokio::sync::Mutex<()>,
    /// Counts the recordings made on this PC, which go first.
    recordings: AtomicU64,
    /// What other devices do, for a terminal that watches.
    activity: broadcast::Sender<String>,
}

impl Host {
    pub fn new() -> Self {
        Self {
            status: Store::new(HostStatus::Off),
            serving: Mutex::default(),
            turn: tokio::sync::Mutex::default(),
            recordings: AtomicU64::new(0),
            activity: broadcast::Sender::new(ACTIVITY_KEPT),
        }
    }

    /// Whether other devices can connect, with the revision it last changed at.
    pub fn status(&self) -> (HostStatus, u64) {
        self.status.read_at(HostStatus::clone)
    }

    pub fn activity(&self) -> broadcast::Receiver<String> {
        self.activity.subscribe()
    }

    /// Open or close the endpoint, as the settings say.
    pub fn follow_settings(app: &AppHandle) {
        let host = app.state::<Self>();
        let mut serving = lock_recovering(&host.serving);
        let previous = serving.take();
        let stop = CancellationToken::new();
        let (app, stopped) = (app.clone(), stop.clone());
        let task = tauri::async_runtime::spawn(async move {
            if let Some(previous) = previous {
                previous.stop.cancel();
                let _ = previous.task.await;
            }
            let host = app.state::<Self>();
            let wanted = app.state::<Settings>().shares();
            let ended = if wanted {
                host.serve(&app, stopped.clone()).await
            } else {
                Ok(())
            };
            // Whoever stopped it says what comes next.
            if stopped.is_cancelled() {
                return;
            }
            host.status.set(|status| {
                *status = match ended {
                    Ok(()) => HostStatus::Off,
                    Err(message) => HostStatus::Failed { message },
                }
            });
        });
        *serving = Some(Serving { stop, task });
    }

    /// Serve until `stop`. Errors are fit to show.
    async fn serve(&self, app: &AppHandle, stop: CancellationToken) -> Result<(), String> {
        let api_key = api_key(app).await?;
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
            .await
            .map_err(|e| {
                log::error!("could not listen on port {PORT}: {e}");
                format!("Couldn't open port {PORT}. Another program may be using it.")
            })?
            .tap_io(|stream| {
                // Partials are small: waiting to batch them only adds lag.
                if let Err(e) = stream.set_nodelay(true) {
                    log::warn!("could not set TCP_NODELAY: {e}");
                }
            });
        log::info!("other devices can transcribe here, on port {PORT}");
        let router = socket::router(api_key.clone(), app.clone(), stop.clone());
        let serving = axum::serve(listener, router).with_graceful_shutdown(stop.cancelled_owned());
        tokio::select! {
            ended = serving.into_future() => ended.map_err(|e| {
                log::error!("the endpoint for other devices failed: {e}");
                "Other devices can't connect anymore. Turn this off and on again.".to_string()
            }),
            never = self.show_address(api_key) => match never {},
        }
    }

    /// Show where other devices connect, which changes when this PC joins
    /// another network, or its first one after startup.
    async fn show_address(&self, api_key: Option<String>) -> Infallible {
        loop {
            let ip = local_ip().unwrap_or(Ipv4Addr::LOCALHOST.into());
            self.status.set(|status| {
                *status = HostStatus::On {
                    address: format!("http://{}", SocketAddr::new(ip, PORT)),
                    api_key: api_key.clone(),
                }
            });
            tokio::time::sleep(ADDRESS_POLL).await;
        }
    }

    /// A recording started on this PC: dictations from other devices let go of
    /// the engine, and are decoded once it is done.
    pub fn yield_to_dictation(&self) {
        self.recordings.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether a dictation from another device is being decoded.
    pub fn transcribing(&self) -> bool {
        self.turn.try_lock().is_err()
    }
}

/// The saved API key, or a new one; `None` if devices need none. Off the async
/// runtime: the credential store blocks.
async fn api_key(app: &AppHandle) -> Result<Option<String>, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || app.state::<Settings>().host_key(new_api_key))
        .await
        .map_err(|e| e.to_string())
        .flatten()
        .map_err(|e| {
            log::error!("no API key for other devices: {e}");
            "Couldn't save an API key in your system keychain.".to_string()
        })
}

pub fn new_api_key() -> Result<String, String> {
    let mut bytes = [0u8; KEY_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(KEY_BYTES * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// This PC's address on its main network. Connecting a UDP socket only picks a
/// route; nothing is sent.
fn local_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// What a connection needs of the app, so a test can stand in for it.
trait Transcriber: Clone + Send + Sync + 'static {
    /// Wakes whenever `snapshot` may have changed.
    fn changes(&self) -> watch::Receiver<u64>;

    fn snapshot(&self) -> ServerState;

    /// Tell the user what a device did.
    fn report(&self, event: String);

    /// Blocks. Errors are fit to show.
    fn change_model(&self, id: &str, action: ModelAction) -> Result<(), String>;

    /// `None` if the dictation was cancelled; errors are fit to show.
    fn transcribe(
        &self,
        audio: Arc<Audio>,
        language: Option<String>,
        on_partial: impl FnMut(String, String) + Send + 'static,
    ) -> impl Future<Output = Option<Result<Outcome, String>>> + Send;
}

impl Transcriber for AppHandle {
    fn changes(&self) -> watch::Receiver<u64> {
        mirror::revisions()
    }

    fn snapshot(&self) -> ServerState {
        self.state::<ModelLibrary>()
            .state(&self.state::<Settings>())
    }

    fn report(&self, event: String) {
        log::info!("{event}");
        // Nobody may be watching.
        let _ = self.state::<Host>().activity.send(event);
    }

    fn change_model(&self, id: &str, action: ModelAction) -> Result<(), String> {
        let entry = catalog::find(id)
            .ok_or_else(|| format!("The server doesn't know the model \"{id}\"."))?;
        let library = self.state::<ModelLibrary>();
        log::info!("a device asks to change {id}: {action:?}");
        match action {
            ModelAction::Select => library
                .select(self, entry)
                .map_err(|e| e.to_string())?
                .map(|_| ())
                .ok_or_else(|| format!("{} isn't downloaded on the server.", entry.display_name)),
            ModelAction::Download { activate } => {
                library.start_download(self, entry, activate);
                Ok(())
            }
            ModelAction::CancelDownload => {
                library.cancel_download(id);
                Ok(())
            }
            ModelAction::Delete => library
                .delete(self, entry)
                .map(|_| ())
                .map_err(|e| e.to_string()),
        }
    }

    async fn transcribe(
        &self,
        audio: Arc<Audio>,
        language: Option<String>,
        on_partial: impl FnMut(String, String) + Send + 'static,
    ) -> Option<Result<Outcome, String>> {
        let host = self.state::<Host>();
        let cache = self.state::<EngineCache>();
        let settings = self.state::<Settings>();
        let _turn = host.turn.lock().await;
        self.state::<Jobs>().yield_to_dictation();
        // Keeps the model, whatever is picked meanwhile.
        let lease = cache.lease(&settings);
        let on_partial = Arc::new(Mutex::new(on_partial));
        let answer = loop {
            // Counted before the check, so a recording that starts after it
            // still takes the engine.
            let recordings = host.recordings.load(Ordering::SeqCst);
            self.state::<Recorder>().until_idle().await;
            if audio.cancelled() {
                break None;
            }
            let engine = match cache.get_or_load(&settings).await {
                Ok(engine) => engine,
                Err(message) => break Some(Err(message)),
            };
            let (worker, heard, language) = (self.clone(), Arc::clone(&audio), language.clone());
            let on_partial = Arc::clone(&on_partial);
            let decoded = tauri::async_runtime::spawn_blocking(move || {
                let give_way = || {
                    heard.cancelled()
                        || worker.state::<Host>().recordings.load(Ordering::SeqCst) != recordings
                };
                dictation::decode(
                    &engine,
                    &heard,
                    language.as_deref(),
                    &give_way,
                    &mut *lock_recovering(&on_partial),
                )
            })
            .await;
            if audio.cancelled() {
                break None;
            }
            let interrupted = host.recordings.load(Ordering::SeqCst) != recordings;
            match decoded {
                Ok(Some(Ok(outcome))) if outcome.complete || !interrupted => {
                    break Some(Ok(outcome));
                }
                Ok(Some(Err(message))) if !interrupted => break Some(Err(message.to_string())),
                Ok(_) => log::info!("a recording on this PC goes first; decoding again after it"),
                Err(e) => {
                    log::error!("dictation task died: {e}");
                    break Some(Err(FAILED.to_string()));
                }
            }
        };
        cache.touch();
        drop(lease);
        answer
    }
}
