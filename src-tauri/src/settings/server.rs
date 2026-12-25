//! The server this PC transcribes on, as saved. Its API key is in the credential store.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerSettings {
    /// Transcribe there instead of on this PC.
    pub enabled: bool,
    pub address: String,
    /// Catalog id of the model the server last had, so its languages are known
    /// before it answers.
    pub model: Option<String>,
}

/// The settings screen's view. An empty address means none was set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    pub enabled: bool,
    pub address: String,
}

impl ServerSettings {
    pub fn view(&self) -> ServerView {
        ServerView {
            enabled: self.enabled,
            address: self.address.clone(),
        }
    }
}
