//! The WebSocket each app keeps open: requests and audio in, state and text out.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::models::decode::Outcome;
use crate::protocol::{
    ClientMessage, ModelAction, ServerMessage, ServerState, PATH, PROTOCOL_VERSION,
};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, timeout};

use crate::dictation::{self, Audio, Microphone};
use crate::library::Library;

/// Far above any request or Opus packet.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const PING_EVERY: Duration = Duration::from_secs(15);
/// Silent this long, pongs included, a client is gone. Its dictation must not
/// keep the engine.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(45);

type Outbox = mpsc::UnboundedSender<ServerMessage>;

#[derive(Clone)]
struct Server {
    api_key: Arc<str>,
    library: Arc<Library>,
}

pub fn router(api_key: Arc<str>, library: Arc<Library>) -> Router {
    Router::new()
        .route(PATH, get(connect))
        .with_state(Server { api_key, library })
}

async fn connect(
    State(server): State<Server>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !is_authorized(&headers, &server.api_key) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(|socket| serve(socket, server.library))
}

fn is_authorized(headers: &HeaderMap, api_key: &str) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "))
        .is_some_and(|key| key.ct_eq(api_key.as_bytes()).into())
}

async fn serve(socket: WebSocket, library: Arc<Library>) {
    log::info!("client connected");
    let (sink, stream) = socket.split();
    let (outbox, messages) = mpsc::unbounded_channel();
    let state = library.watch();
    // Whichever ends first, the connection is over.
    tokio::select! {
        () = send(sink, messages, state) => {}
        () = receive(stream, Connection::new(library, outbox)) => {}
    }
    log::info!("client disconnected");
}

/// Write the hello, then the state on every change, messages and pings, until
/// the client is gone.
async fn send(
    mut sink: SplitSink<WebSocket, Message>,
    mut messages: mpsc::UnboundedReceiver<ServerMessage>,
    mut state: watch::Receiver<ServerState>,
) {
    let mut next = ServerMessage::Hello {
        protocol: PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    // So the first state follows the hello.
    state.mark_changed();
    let mut pings = interval(PING_EVERY);
    loop {
        let json = serde_json::to_string(&next).expect("server messages serialize");
        if sink.send(Message::Text(json.into())).await.is_err() {
            return;
        }
        next = loop {
            tokio::select! {
                // The state first, so an answer never overtakes what it did.
                biased;
                Ok(()) = state.changed() => {
                    break ServerMessage::State(state.borrow_and_update().clone());
                }
                Some(message) = messages.recv() => break message,
                _ = pings.tick() => {
                    if sink.send(Message::Ping(axum::body::Bytes::new())).await.is_err() {
                        return;
                    }
                }
            }
        };
    }
}

async fn receive(mut stream: SplitStream<WebSocket>, mut connection: Connection) {
    while let Ok(Some(Ok(message))) = timeout(CLIENT_TIMEOUT, stream.next()).await {
        match message {
            Message::Binary(frame) => connection.hear(&frame),
            Message::Text(json) => match serde_json::from_str(&json) {
                Ok(request) => connection.handle(request),
                Err(e) => {
                    log::warn!("closing a connection that isn't speaking the protocol: {e}");
                    return;
                }
            },
            Message::Close(_) => return,
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }
}

struct Dictation {
    audio: Arc<Audio>,
    /// `None` once all its audio is in.
    microphone: Option<Microphone>,
}

/// One client's requests. Dropping it cancels its dictations.
struct Connection {
    library: Arc<Library>,
    outbox: Outbox,
    /// Every dictation not yet answered, by the client's id.
    dictations: HashMap<u32, Dictation>,
}

impl Connection {
    fn new(library: Arc<Library>, outbox: Outbox) -> Self {
        Self {
            library,
            outbox,
            dictations: HashMap::new(),
        }
    }

    fn handle(&mut self, request: ClientMessage) {
        match request {
            ClientMessage::Model { id, model, action } => self.change_model(id, model, action),
            ClientMessage::Start { id, language } => self.start(id, language),
            ClientMessage::Finish { id } => {
                if let Some(dictation) = self.dictations.get_mut(&id) {
                    dictation.microphone = None;
                    dictation.audio.finish();
                }
            }
            ClientMessage::Cancel { id } => self.cancel(id),
        }
    }

    /// On its own task: deleting waits for the engine, and must not hold up
    /// the audio behind it.
    fn change_model(&self, id: u32, model: String, action: ModelAction) {
        let (library, outbox) = (Arc::clone(&self.library), self.outbox.clone());
        tokio::spawn(async move {
            let done = match action {
                ModelAction::Select => library.select(&model),
                ModelAction::Download => library.download(&model),
                ModelAction::CancelDownload => {
                    library.cancel_download(&model);
                    Ok(())
                }
                ModelAction::Delete => library.delete(&model).await,
            };
            let _ = outbox.send(match done {
                Ok(()) => ServerMessage::Done { id },
                Err(message) => ServerMessage::Refused { id, message },
            });
        });
    }

    fn start(&mut self, id: u32, language: Option<String>) {
        // An answered dictation's decoder has let go of its audio.
        self.dictations
            .retain(|_, dictation| Arc::strong_count(&dictation.audio) > 1);

        let audio = Arc::new(Audio::default());
        let microphone = match Microphone::new(Arc::clone(&audio)) {
            Ok(microphone) => Some(microphone),
            Err(message) => return self.fail(id, message),
        };
        self.dictations.insert(
            id,
            Dictation {
                audio: Arc::clone(&audio),
                microphone,
            },
        );
        tokio::spawn(transcribe(
            Arc::clone(&self.library),
            self.outbox.clone(),
            id,
            audio,
            language,
        ));
    }

    /// Audio with no dictation is the tail of one that failed or was cancelled.
    fn hear(&mut self, frame: &[u8]) {
        let Some((id, packet)) = frame.split_first_chunk() else {
            return;
        };
        let id = u32::from_le_bytes(*id);
        let heard = self
            .dictations
            .get_mut(&id)
            .and_then(|dictation| dictation.microphone.as_mut())
            .map(|microphone| microphone.push(packet));
        if let Some(Err(message)) = heard {
            self.cancel(id);
            self.fail(id, message);
        }
    }

    fn cancel(&mut self, id: u32) {
        if let Some(dictation) = self.dictations.remove(&id) {
            dictation.audio.cancel();
        }
    }

    fn fail(&self, id: u32, message: String) {
        let _ = self.outbox.send(failed(id, message));
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        for dictation in self.dictations.values() {
            dictation.audio.cancel();
        }
    }
}

/// Send a dictation's text as it comes, then its answer. A cancelled one gets
/// none, and sending fails only once the client is gone.
async fn transcribe(
    library: Arc<Library>,
    outbox: Outbox,
    id: u32,
    audio: Arc<Audio>,
    language: Option<String>,
) {
    let partials = outbox.clone();
    let on_partial = move |(committed, tentative)| {
        let _ = partials.send(ServerMessage::Partial {
            id,
            committed,
            tentative,
        });
    };
    let answer = match dictation::transcribe(&library, audio, language, on_partial).await {
        None => return,
        Some(Ok(Outcome {
            text,
            complete,
            heard_speech,
            language,
        })) => ServerMessage::Transcript {
            id,
            text,
            complete,
            heard_speech,
            language,
        },
        Some(Err(message)) => failed(id, message),
    };
    let _ = outbox.send(answer);
}

fn failed(id: u32, message: impl Into<String>) -> ServerMessage {
    ServerMessage::DictationFailed {
        id,
        message: message.into(),
    }
}

#[cfg(test)]
#[path = "../tests/unit/socket.rs"]
mod tests;
