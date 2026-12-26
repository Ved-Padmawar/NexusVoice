//! The servers this PC can transcribe on, and this PC as one, as saved. The API
//! keys are in the credential store.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ServerIcon {
    #[default]
    Server,
    Desktop,
    Laptop,
    Home,
    Office,
    Cloud,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SavedServer {
    pub id: u32,
    pub name: String,
    /// Files from before icons have none.
    #[serde(default)]
    pub icon: ServerIcon,
    pub address: String,
    /// Whether a key is saved for it.
    pub has_key: bool,
    /// Catalog id of the model it last had, so its languages are known before
    /// it answers.
    pub model: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerSettings {
    /// The one that transcribes; `None` while this PC does.
    pub using: Option<u32>,
    pub saved: Vec<SavedServer>,
}

impl ServerSettings {
    pub fn in_use(&self) -> Option<&SavedServer> {
        self.using.and_then(|id| self.get(id))
    }

    pub fn get(&self, id: u32) -> Option<&SavedServer> {
        self.saved.iter().find(|server| server.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut SavedServer> {
        self.saved.iter_mut().find(|server| server.id == id)
    }

    pub fn next_id(&self) -> u32 {
        self.saved.iter().map(|server| server.id).max().unwrap_or(0) + 1
    }
}

/// This PC as a server for other devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct HostSettings {
    /// Has no effect while a server transcribes.
    pub enabled: bool,
    pub require_key: bool,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            require_key: true,
        }
    }
}
