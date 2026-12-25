//! The protocol between two copies of this app: the server, which shares its
//! transcription, and the client, which uses it. One WebSocket at [`PATH`],
//! authorized with `Authorization: Bearer <api key>` if the server asks for one.
//!
//! Messages are JSON text frames, [`ClientMessage`] one way and
//! [`ServerMessage`] the other. Audio is binary frames: the dictation's id as
//! four little-endian bytes, then one Opus packet of [`SAMPLE_RATE`] mono.
//!
//! Requests and dictations are numbered by the client, each number once in a
//! connection.
//!
//! The server opens with [`ServerMessage::Hello`], then [`ServerMessage::State`]
//! now and after every change. A client that speaks another
//! [`PROTOCOL_VERSION`] must stop there.

use serde::{Deserialize, Serialize};

use crate::models::library::{Download, DownloadedModel};

/// Raised by any change an older client or server would misread.
pub const PROTOCOL_VERSION: u32 = 1;
pub const PATH: &str = "/ws";
pub const SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Change a model. Answered with [`ServerMessage::Done`] or
    /// [`ServerMessage::Refused`], after the state that shows it.
    Model {
        id: u32,
        model: String,
        action: ModelAction,
    },
    /// Begin a dictation.
    Start {
        id: u32,
        /// The saved language: a code, `auto`, or `None` for the default.
        language: Option<String>,
        /// Spoken as it is sent: decode along, and tell the text so far.
        /// Otherwise it is already recorded, and decoded once it is all in.
        live: bool,
    },
    /// All audio was sent. Answered with [`ServerMessage::Transcript`] or
    /// [`ServerMessage::DictationFailed`].
    Finish { id: u32 },
    /// Drop the dictation. Nothing more is sent about it.
    Cancel { id: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelAction {
    /// Load a downloaded model in place of the current one, once any dictation
    /// in progress ends.
    Select,
    /// Fetch it in the background.
    Download {
        /// Make it the active one once it is on disk.
        activate: bool,
    },
    CancelDownload,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Hello {
        protocol: u32,
        /// The server's release.
        version: String,
        /// What its computer is called.
        name: String,
    },
    State(ServerState),
    /// The dictation's text so far. Only what is new of the settled part, so a
    /// long dictation doesn't send its beginning again with every word.
    Partial {
        id: u32,
        /// How many bytes of the settled text so far stay.
        kept: usize,
        /// Settled text to put after them.
        committed: String,
        /// Still open to revision, replacing the last.
        tentative: String,
    },
    Transcript {
        id: u32,
        text: String,
        /// `false` when the end of the recording may be missing.
        complete: bool,
        /// Voice detection found speech that no words came from.
        heard_speech: bool,
        /// The transcript's language, if known.
        language: Option<String>,
    },
    DictationFailed {
        id: u32,
        message: String,
    },
    Done {
        id: u32,
    },
    /// The request could not be carried out.
    Refused {
        id: u32,
        message: String,
    },
}

/// What the server has, in the shapes its own windows show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerState {
    /// Catalog id of the model it transcribes with; `None` while it has none.
    pub selected: Option<String>,
    pub models: Vec<DownloadedModel>,
    pub downloads: Vec<Download>,
}
