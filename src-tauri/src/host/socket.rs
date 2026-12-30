//! The WebSocket each other device keeps open: requests and audio in, state
//! and text out.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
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
use tokio_util::sync::CancellationToken;

use crate::models::decode::Outcome;
use crate::models::library::LibraryState;
use crate::models::Hints;
use crate::server::protocol::{ClientMessage, ModelAction, ServerMessage, PATH, PROTOCOL_VERSION};

use super::dictation::{Audio, Microphone};
use super::Transcriber;

/// Far above any request or Opus packet.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const PING_EVERY: Duration = Duration::from_secs(15);
/// Silent this long, pongs included, a client is gone. Its dictation must not
/// keep the engine.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(45);

type Outbox = mpsc::UnboundedSender<ServerMessage>;

struct Endpoint<T> {
    /// `None` lets every device in.
    api_key: Option<String>,
    transcriber: T,
    /// Ends every open connection.
    stop: CancellationToken,
}

pub fn router<T: Transcriber>(
    api_key: Option<String>,
    transcriber: T,
    stop: CancellationToken,
) -> Router {
    Router::new()
        .route(PATH, get(connect::<T>))
        .with_state(Arc::new(Endpoint {
            api_key,
            transcriber,
            stop,
        }))
}

async fn connect<T: Transcriber>(
    State(endpoint): State<Arc<Endpoint<T>>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    // Only a web page has an origin, and any page the user opens can try this
    // address.
    if headers.contains_key(header::ORIGIN) {
        log::warn!("refused a web page that tried to connect");
        return StatusCode::FORBIDDEN.into_response();
    }
    if !is_authorized(&headers, endpoint.api_key.as_deref()) {
        log::warn!("refused a device without the right API key");
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            endpoint
                .transcriber
                .report("A device connected".to_string());
            endpoint
                .stop
                .run_until_cancelled(serve(socket, endpoint.transcriber.clone()))
                .await;
            endpoint
                .transcriber
                .report("A device disconnected".to_string());
        })
}

fn is_authorized(headers: &HeaderMap, api_key: Option<&str>) -> bool {
    let Some(api_key) = api_key else {
        return true;
    };
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "))
        .is_some_and(|key| key.ct_eq(api_key.as_bytes()).into())
}

async fn serve<T: Transcriber>(socket: WebSocket, transcriber: T) {
    let (sink, stream) = socket.split();
    let (outbox, messages) = mpsc::unbounded_channel();
    // Whichever ends first, the connection is over.
    tokio::select! {
        () = send(sink, messages, transcriber.clone()) => {}
        () = receive(stream, Connection::new(transcriber, outbox)) => {}
    }
}

/// Write the hello, then the state on every change, messages and pings, until
/// the client is gone.
async fn send(
    mut sink: SplitSink<WebSocket, Message>,
    mut messages: mpsc::UnboundedReceiver<ServerMessage>,
    transcriber: impl Transcriber,
) {
    let mut next = ServerMessage::Hello {
        protocol: PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").to_string(),
        name: sysinfo::System::host_name().unwrap_or_else(|_| "Server".to_string()),
    };
    let mut changes = transcriber.changes();
    // So the first state follows the hello.
    changes.mark_changed();
    let mut sent = None;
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
                Some(state) = newer_state(&mut changes, &transcriber, sent.as_ref()) => {
                    sent = Some(state.clone());
                    break ServerMessage::State(state);
                }
                Some(message) = messages.recv() => break message,
                _ = pings.tick() => {
                    if sink.send(Message::Ping(Bytes::new())).await.is_err() {
                        return;
                    }
                }
            }
        };
    }
}

/// The state once it differs from the one `sent`: the app commits plenty that
/// other devices don't see.
async fn newer_state(
    changes: &mut watch::Receiver<u64>,
    transcriber: &impl Transcriber,
    sent: Option<&LibraryState>,
) -> Option<LibraryState> {
    while changes.changed().await.is_ok() {
        let state = transcriber.snapshot();
        if sent != Some(&state) {
            return Some(state);
        }
    }
    None
}

async fn receive(mut stream: SplitStream<WebSocket>, mut connection: Connection<impl Transcriber>) {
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

/// One device's requests. Dropping it cancels its dictations.
struct Connection<T> {
    transcriber: T,
    outbox: Outbox,
    /// Every dictation not yet answered, by the client's id.
    dictations: HashMap<u32, Dictation>,
}

impl<T: Transcriber> Connection<T> {
    fn new(transcriber: T, outbox: Outbox) -> Self {
        Self {
            transcriber,
            outbox,
            dictations: HashMap::new(),
        }
    }

    fn handle(&mut self, request: ClientMessage) {
        match request {
            ClientMessage::Model { id, model, action } => self.change_model(id, model, action),
            ClientMessage::Start { id, hints, live } => self.start(id, hints, live),
            ClientMessage::Finish { id } => {
                if let Some(dictation) = self.dictations.get_mut(&id) {
                    dictation.microphone = None;
                    dictation.audio.finish();
                }
            }
            ClientMessage::Cancel { id } => self.cancel(id),
        }
    }

    /// Off the connection: a change writes files, and must not hold up the
    /// audio behind it.
    fn change_model(&self, id: u32, model: String, action: ModelAction) {
        let (transcriber, outbox) = (self.transcriber.clone(), self.outbox.clone());
        tokio::task::spawn_blocking(move || {
            let _ = outbox.send(match transcriber.change_model(&model, action) {
                Ok(()) => ServerMessage::Done { id },
                Err(message) => ServerMessage::Refused { id, message },
            });
        });
    }

    fn start(&mut self, id: u32, hints: Hints, live: bool) {
        // Replaced without this, a dictation with the same id would hold the
        // engine for good, waiting for audio that no longer reaches it.
        self.cancel(id);
        // An answered dictation's decoder has let go of its audio.
        self.dictations
            .retain(|_, dictation| Arc::strong_count(&dictation.audio) > 1);

        let audio = Arc::new(Audio::new(live));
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
            self.transcriber.clone(),
            self.outbox.clone(),
            id,
            audio,
            hints,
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
        let _ = self
            .outbox
            .send(ServerMessage::DictationFailed { id, message });
    }
}

impl<T> Drop for Connection<T> {
    fn drop(&mut self) {
        for dictation in self.dictations.values() {
            dictation.audio.cancel();
        }
    }
}

/// Send a dictation's text as it comes, then its answer. A cancelled one gets
/// none, and sending fails only once the client is gone.
async fn transcribe(
    transcriber: impl Transcriber,
    outbox: Outbox,
    id: u32,
    audio: Arc<Audio>,
    hints: Hints,
) {
    let partials = outbox.clone();
    let mut settled = String::new();
    let on_partial = move |committed: String, tentative| {
        // Decoding again after a recording on this PC starts the text over.
        let kept = if committed.starts_with(&settled) {
            settled.len()
        } else {
            0
        };
        settled.replace_range(kept.., &committed[kept..]);
        let _ = partials.send(ServerMessage::Partial {
            id,
            kept,
            committed: committed[kept..].to_string(),
            tentative,
        });
    };
    let heard = Arc::clone(&audio);
    let answer = transcriber.transcribe(audio, hints, on_partial).await;
    transcriber.report(format!(
        "Dictation: {:.1} s of audio, {} {} ms after it ended",
        heard.duration().as_secs_f32(),
        match &answer {
            None => "cancelled",
            Some(Ok(_)) => "answered",
            Some(Err(_)) => "failed",
        },
        heard.since_end().as_millis(),
    ));
    let answer = match answer {
        None => return,
        Some(Ok(Outcome {
            text,
            complete,
            heard_speech,
            language,
            hinted,
        })) => ServerMessage::Transcript {
            id,
            text,
            complete,
            heard_speech,
            language,
            hinted,
        },
        Some(Err(message)) => ServerMessage::DictationFailed { id, message },
    };
    let _ = outbox.send(answer);
}

#[cfg(test)]
#[path = "../../tests/unit/host/socket.rs"]
mod tests;
