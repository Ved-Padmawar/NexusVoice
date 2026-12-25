//! The protocol between the app and a self-hosted server: one WebSocket at
//! [`PATH`], authorized with `Authorization: Bearer <api key>`.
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
use specta::Type;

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
    /// Fetch it in the background. The first model is selected once it is there.
    Download,
    CancelDownload,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Hello {
        protocol: u32,
        /// The server's release, to show the user.
        version: String,
    },
    State(ServerState),
    /// The dictation's text so far, replacing the last partial.
    Partial {
        id: u32,
        committed: String,
        /// Still open to revision.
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerState {
    /// Every model in the server's catalog.
    pub models: Vec<RemoteModel>,
    /// The selected model, which survives a restart.
    pub selected: Option<String>,
    pub engine: EngineStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteModel {
    pub id: String,
    pub status: ModelStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelStatus {
    Absent,
    Downloading { percent: u8 },
    DownloadFailed { message: String },
    Downloaded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineStatus {
    /// No model is selected.
    Idle,
    Loading,
    /// `backend` is "cuda", "vulkan" or "cpu".
    Ready {
        backend: String,
    },
    Failed {
        message: String,
    },
}
