//! The app's side of a command: does what the matching button in the window
//! does, and tells the terminal how it went.

use std::fmt::Write as _;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines, ReadHalf, WriteHalf,
};
use tokio::sync::broadcast::error::RecvError;

use crate::bridge::commands::{self, error::ApiError};
use crate::host::{Host, HostStatus};
use crate::mirror;
use crate::models::catalog::{self, ModelEntry};
use crate::models::library::{Download, DownloadStatus, LibraryState, ModelLibrary};
use crate::server::{Link, Server};
use crate::session::Recorder;
use crate::settings::Settings;

use super::{line_of, pipe, Reply, Request};

const MB: u64 = 1024 * 1024;
/// How long a command waits for the server to answer.
const SERVER_TIMEOUT: Duration = Duration::from_secs(10);

/// Take commands from now on.
pub fn listen(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let listening = async {
            let mut listener = pipe::Listener::new(&app.config().identifier)?;
            loop {
                let stream = listener.accept().await?;
                tauri::async_runtime::spawn(answer(app.clone(), stream));
            }
        };
        let ended: std::io::Result<()> = listening.await;
        if let Err(e) = ended {
            log::error!("commands from a terminal no longer work: {e}");
        }
    });
}

struct Terminal<S> {
    input: Lines<BufReader<ReadHalf<S>>>,
    output: WriteHalf<S>,
}

impl<S: AsyncRead + AsyncWrite> Terminal<S> {
    fn new(stream: S) -> Self {
        let (input, output) = tokio::io::split(stream);
        Self {
            input: BufReader::new(input).lines(),
            output,
        }
    }

    async fn send(&mut self, reply: Reply) {
        // The terminal may be gone.
        let _ = self.output.write_all(&line_of(&reply)).await;
    }

    async fn print(&mut self, text: impl Into<String>) {
        self.send(Reply::Line(text.into())).await;
    }
}

async fn answer<S: AsyncRead + AsyncWrite>(app: AppHandle, stream: S) {
    let mut terminal = Terminal::new(stream);
    let Ok(Some(line)) = terminal.input.next_line().await else {
        return;
    };
    let mut closes = false;
    let done = match serde_json::from_str(&line) {
        Ok(request) => {
            log::info!("asked from a terminal: {request:?}");
            closes = matches!(
                request,
                Request::Serve {
                    started: true,
                    background: false,
                    ..
                }
            );
            perform(&app, request, &mut terminal).await
        }
        Err(e) => {
            log::warn!("a terminal asked for something unknown: {e}");
            Err("Restart NexusVoice to finish its update.".to_string())
        }
    };
    if let Err(message) = done {
        terminal.send(Reply::Failed(message)).await;
    }
    if closes {
        close_unless_used(&app);
    }
}

/// Close the app `serve` started, unless its window is open or a dictation is
/// going on.
fn close_unless_used(app: &AppHandle) {
    let window_open = app
        .get_webview_window("main")
        .is_some_and(|window| window.is_visible().unwrap_or(true));
    if !window_open && app.state::<Recorder>().hold_for_restart() {
        log::info!("closing with the terminal that started the app");
        app.exit(0);
    }
}

/// Errors are fit to show.
async fn perform<S: AsyncRead + AsyncWrite>(
    app: &AppHandle,
    request: Request,
    terminal: &mut Terminal<S>,
) -> Result<(), String> {
    match request {
        Request::Serve {
            model, background, ..
        } => serve(app, model, background, terminal).await,
        Request::StopServing => {
            if !app.state::<Settings>().shares() {
                terminal.print("This PC isn't shared.").await;
                return Ok(());
            }
            set_sharing(app, false).await?;
            terminal.print("This PC is no longer shared.").await;
            Ok(())
        }
        Request::Models => {
            terminal.print(model_list(&models(app).await?)).await;
            Ok(())
        }
        Request::UseModel(name) => use_model(app, find_model(&name)?, terminal).await,
        Request::Status => {
            terminal.print(status(app).await).await;
            Ok(())
        }
    }
}

/// In the foreground this lasts until the terminal is gone, and leaves sharing
/// as it found it.
async fn serve<S: AsyncRead + AsyncWrite>(
    app: &AppHandle,
    model: Option<String>,
    background: bool,
    terminal: &mut Terminal<S>,
) -> Result<(), String> {
    // A misspelled name should change nothing.
    let model = model.as_deref().map(find_model).transpose()?;
    let shared_before = app.state::<Settings>().shares();
    let mut activity = app.state::<Host>().activity();
    let (address, api_key) = open(app).await?;
    let shared = async {
        if let Some(model) = model {
            use_model(app, model, terminal).await?;
        } else if models(app).await?.selected.is_none() {
            terminal
                .print("There is no model yet: get one with `nexusvoice model <name>`.")
                .await;
        }
        terminal
            .print(format!("Sharing this PC at {address}"))
            .await;
        terminal
            .print(api_key.map_or_else(
                || "No API key needed".to_string(),
                |key| format!("API key: {key}"),
            ))
            .await;
        if background {
            terminal
                .print("It goes on from the tray. `nexusvoice serve stop` ends it.")
                .await;
            return Ok(());
        }
        terminal.print("Press Ctrl+C to stop.").await;
        let mut in_use = model_in_use(app);
        let mut changes = mirror::revisions();
        loop {
            tokio::select! {
                event = activity.recv() => match event {
                    Ok(event) => terminal.print(timed(&event)).await,
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return Ok(()),
                },
                _ = changes.changed() => {
                    if !app.state::<Settings>().shares() {
                        terminal.print("This PC is no longer shared.").await;
                        return Ok(());
                    }
                    let now = model_in_use(app);
                    if let Some(name) = now.filter(|_| now != in_use) {
                        terminal.print(timed(&format!("{name} is now in use"))).await;
                    }
                    in_use = now;
                }
                _ = terminal.input.next_line() => return Ok(()),
            }
        }
    }
    .await;
    if !background && !shared_before && app.state::<Settings>().shares() {
        set_sharing(app, false).await?;
    }
    shared
}

fn timed(event: &str) -> String {
    format!("{}  {event}", chrono::Local::now().format("%H:%M:%S"))
}

fn model_in_use(app: &AppHandle) -> Option<&'static str> {
    app.state::<ModelLibrary>()
        .usable(&app.state::<Settings>())
        .map(|entry| entry.display_name.as_str())
}

/// Start sharing, and return the address and API key.
async fn open(app: &AppHandle) -> Result<(String, Option<String>), String> {
    let host = app.state::<Host>();
    let mut changes = mirror::revisions();
    let (mut status, before) = host.status();
    if !matches!(status, HostStatus::On { .. }) {
        set_sharing(app, true).await?;
    }
    loop {
        let rev;
        (status, rev) = host.status();
        match status {
            HostStatus::On { address, api_key } => return Ok((address, api_key)),
            HostStatus::Failed { message } if rev != before => return Err(message),
            _ => {
                let _ = changes.changed().await;
            }
        }
    }
}

async fn set_sharing(app: &AppHandle, enabled: bool) -> Result<(), String> {
    commands::set_sharing(app.clone(), enabled)
        .await
        .map(|_| ())
        .map_err(ApiError::into_message)
}

/// Switch to `entry` on the computer that transcribes, downloading it first if
/// needed. The download goes on without the terminal.
async fn use_model<S: AsyncRead + AsyncWrite>(
    app: &AppHandle,
    entry: &'static ModelEntry,
    terminal: &mut Terminal<S>,
) -> Result<(), String> {
    let name = &entry.display_name;
    let mut changes = mirror::revisions();
    let state = models(app).await?;
    if state.selected.as_deref() == Some(&entry.id) {
        terminal.print(format!("{name} is in use.")).await;
        return Ok(());
    }
    if has(&state, entry) {
        commands::set_model_override(app.clone(), entry.id.clone())
            .await
            .map_err(ApiError::into_message)?;
    } else {
        commands::start_model_download(app.clone(), entry.id.clone(), true)
            .await
            .map_err(ApiError::into_message)?;
        loop {
            let state = models_now(app)?;
            match state.downloads.iter().find(|d| d.id == entry.id) {
                Some(Download {
                    status: DownloadStatus::Error,
                    error,
                    ..
                }) => {
                    return Err(error
                        .clone()
                        .unwrap_or_else(|| format!("Couldn't download {name}.")));
                }
                Some(download) => {
                    let progress = format!("Downloading {name}: {}%", download.progress);
                    terminal.send(Reply::Progress(progress)).await;
                }
                None if has(&state, entry) => break,
                None => return Err(format!("The download of {name} was cancelled.")),
            }
            tokio::select! {
                _ = changes.changed() => {}
                _ = terminal.input.next_line() => return Ok(()),
            }
        }
    }
    terminal.print(format!("{name} is now in use.")).await;
    Ok(())
}

fn has(state: &LibraryState, entry: &ModelEntry) -> bool {
    state.models.iter().any(|model| model.variant == entry.id)
}

/// By id or by the name shown.
fn find_model(name: &str) -> Result<&'static ModelEntry, String> {
    catalog::all()
        .iter()
        .find(|entry| {
            entry.id.eq_ignore_ascii_case(name) || entry.display_name.eq_ignore_ascii_case(name)
        })
        .ok_or_else(|| format!("There is no model \"{name}\". `nexusvoice models` lists them."))
}

/// The models of the computer that transcribes, once a server has answered or
/// this PC's disk was looked at again.
async fn models(app: &AppHandle) -> Result<LibraryState, String> {
    if let Some(id) = app.state::<Settings>().server_id() {
        let mut changes = mirror::revisions();
        let answered = async {
            while app.state::<Server>().is_connecting(id) && changes.changed().await.is_ok() {}
        };
        let _ = tokio::time::timeout(SERVER_TIMEOUT, answered).await;
    } else {
        ModelLibrary::find_usable(app).await;
    }
    models_now(app)
}

fn models_now(app: &AppHandle) -> Result<LibraryState, String> {
    let settings = app.state::<Settings>();
    if !settings.uses_server() {
        return Ok(app.state::<ModelLibrary>().state(&settings));
    }
    let server = app.state::<Server>().status();
    match server.link {
        Link::Online => Ok(LibraryState {
            selected: server.selected,
            models: server.models,
            downloads: server.downloads,
        }),
        Link::Offline { message } => Err(message),
        Link::Off | Link::Connecting => Err("Still connecting to your server.".to_string()),
    }
}

fn model_list(state: &LibraryState) -> String {
    let width = |of: fn(&ModelEntry) -> &str| {
        let widths = catalog::all().iter().map(|entry| of(entry).chars().count());
        widths.max().unwrap_or_default()
    };
    let (names, ids) = (width(|e| &e.display_name), width(|e| &e.id));
    let mut list = String::new();
    for here in [true, false] {
        for entry in catalog::all().iter().filter(|e| has(state, e) == here) {
            let note = if state.selected.as_deref() == Some(&entry.id) {
                "in use"
            } else if here {
                "downloaded"
            } else {
                ""
            };
            let row = format!(
                "{:names$}  {:ids$}  {:>5} MB  {note}",
                entry.display_name,
                entry.id,
                entry.size_bytes / MB,
            );
            let _ = writeln!(list, "{}", row.trim_end());
        }
    }
    list.truncate(list.trim_end().len());
    list
}

async fn status(app: &AppHandle) -> String {
    let settings = app.state::<Settings>();
    let place = settings
        .server_id()
        .and_then(|id| settings.saved_server(id))
        .map_or_else(|| "this PC".to_string(), |server| server.name);
    let model = match models(app).await {
        Ok(state) => state
            .selected
            .and_then(|id| catalog::find(&id))
            .map_or_else(
                || "none yet".to_string(),
                |entry| entry.display_name.clone(),
            ),
        Err(message) => message,
    };
    let sharing = match app.state::<Host>().status().0 {
        HostStatus::Off => "off".to_string(),
        HostStatus::On { address, .. } => address,
        HostStatus::Failed { message } => message,
    };
    format!("Transcribes on:  {place}\nModel:           {model}\nSharing this PC: {sharing}")
}
