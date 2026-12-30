//! Smart-formatting provider settings. Each provider keeps its own endpoint,
//! so switching between them and back preserves what was entered for each.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::text::llm::config::{check_base_url, is_anthropic, same_server, FormatConfig};

use super::secrets::{ApiKey, Secrets};

pub(super) const DEFAULT_PROVIDER: &str = "ollama";

/// One provider's endpoint as saved. Its key is in the credential store.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Endpoint {
    pub base_url: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormatterSettings {
    pub enabled: bool,
    /// Preset id of the active provider (`ollama`, `openai`, …).
    pub provider: String,
    pub endpoints: HashMap<String, Endpoint>,
}

impl Default for FormatterSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: DEFAULT_PROVIDER.to_string(),
            endpoints: HashMap::new(),
        }
    }
}

impl FormatterSettings {
    /// The settings screen's view; `keyed` are the providers with a saved key.
    pub fn view(&self, keyed: &BTreeSet<String>) -> FormatterView {
        FormatterView {
            enabled: self.enabled,
            provider: self.provider.clone(),
            profiles: self
                .endpoints
                .iter()
                .map(|(provider, endpoint)| {
                    let view = ProfileView {
                        base_url: endpoint.base_url.clone(),
                        model: endpoint.model.clone(),
                        has_api_key: keyed.contains(provider),
                    };
                    (provider.clone(), view)
                })
                .collect(),
        }
    }

    pub fn resolve(&self, secrets: &Secrets) -> FormatConfig {
        let endpoint = self
            .endpoints
            .get(&self.provider)
            .cloned()
            .unwrap_or_default();
        let api_key = if self.enabled {
            secrets
                .api_key(ApiKey::Formatter(&self.provider))
                .unwrap_or_default()
        } else {
            String::new()
        };
        active_config(self.enabled, &self.provider, endpoint, api_key)
    }
}

/// The settings screen's view: whether a key is saved, never the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FormatterView {
    pub enabled: bool,
    pub provider: String,
    pub profiles: HashMap<String, ProfileView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
}

/// One provider's endpoint from the provider modal. Saving it touches only that
/// endpoint, so a toggle landing mid-save can't bring back an older one.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FormatterDraft {
    pub provider: String,
    pub profile: ProfileUpdate,
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileUpdate {
    pub base_url: String,
    pub model: String,
    /// `None` keeps the key saved for this server, an empty string removes it.
    pub api_key: Option<String>,
}

impl FormatterDraft {
    /// Reject an address no request could reach. An empty address is a draft
    /// in progress, not an error.
    pub fn validate(&self) -> Result<(), &'static str> {
        if is_anthropic(&self.provider) || self.profile.base_url.trim().is_empty() {
            return Ok(());
        }
        check_base_url(&self.profile.base_url)
    }

    fn endpoint(&self) -> Endpoint {
        Endpoint {
            base_url: self.profile.base_url.trim().to_string(),
            model: self.profile.model.trim().to_string(),
        }
    }

    /// Make this the active endpoint and turn formatting on.
    pub fn apply(&self, saved: &mut FormatterSettings) {
        saved
            .endpoints
            .insert(self.provider.clone(), self.endpoint());
        saved.provider.clone_from(&self.provider);
        saved.enabled = true;
    }

    pub fn typed_key(&self) -> Option<&str> {
        self.profile.api_key.as_deref().map(str::trim)
    }

    /// Whether this is still the server the provider's key was saved for: a
    /// key never goes to another one.
    pub fn is_same_server(&self, saved: &FormatterSettings) -> bool {
        is_anthropic(&self.provider)
            || saved
                .endpoints
                .get(&self.provider)
                .is_some_and(|e| same_server(&e.base_url, &self.profile.base_url))
    }

    pub fn resolve(&self, saved: &FormatterSettings, secrets: &Secrets) -> FormatConfig {
        let api_key = match self.typed_key() {
            Some(key) => key.to_string(),
            None if self.is_same_server(saved) => secrets
                .api_key(ApiKey::Formatter(&self.provider))
                .unwrap_or_default(),
            None => String::new(),
        };
        active_config(true, &self.provider, self.endpoint(), api_key)
    }
}

fn active_config(
    enabled: bool,
    provider: &str,
    endpoint: Endpoint,
    api_key: String,
) -> FormatConfig {
    FormatConfig {
        enabled,
        provider: provider.to_string(),
        base_url: endpoint.base_url,
        model: endpoint.model,
        api_key,
    }
}
