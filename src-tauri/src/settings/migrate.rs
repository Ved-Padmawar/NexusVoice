//! First run after the upgrade to `settings.json`: read the one-file-per-setting
//! layout of earlier versions, moving formatter keys into the credential store.
//! The old files are removed once `settings.json` is written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::formatter::{Endpoint, FormatterSettings, DEFAULT_PROVIDER};
use super::secrets::{ApiKey, Secrets};
use super::{HotkeyBindings, SettingsFile};

const HOTKEYS: &str = "hotkeys.json";
const MODEL: &str = "model_override";
const MODEL_UNLOAD: &str = "model_unload";
const LANGUAGE: &str = "language";
const INPUT_DEVICE: &str = "input_device";
const FORMATTER: &str = "format_config.json";

/// `format_config.json` as earlier versions wrote it: one profile per provider.
/// Every field may be missing; an absent one must load, not wipe the setup.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyFormatConfig {
    #[serde(default)]
    enabled: bool,
    #[serde(default = "default_provider")]
    provider: String,
    #[serde(default)]
    profiles: HashMap<String, LegacyProfile>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LegacyProfile {
    base_url: String,
    model: String,
    api_key: String,
}

fn default_provider() -> String {
    DEFAULT_PROVIDER.to_string()
}

pub struct Imported {
    pub file: SettingsFile,
    sources: Vec<PathBuf>,
}

impl Imported {
    pub fn remove_sources(&self) {
        for path in &self.sources {
            if let Err(e) = std::fs::remove_file(path) {
                log::warn!("could not remove {}: {e}", path.display());
            }
        }
    }
}

pub fn import(dir: &Path, secrets: &Secrets) -> Imported {
    let mut sources = Vec::new();
    let mut read = |name: &str| {
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path).ok()?;
        sources.push(path);
        Some(text)
    };
    let trimmed =
        |text: Option<String>| text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    let hotkeys = read(HOTKEYS)
        .and_then(|json| serde_json::from_str::<HashMap<String, String>>(&json).ok())
        .map_or_default(|map| {
            let get = |key: &str| {
                map.get(key)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            };
            HotkeyBindings {
                push_to_talk: get("pushToTalk"),
                dictation: get("dictation"),
                dictation_commit: get("dictationCommit"),
            }
        });
    let model = trimmed(read(MODEL));
    let model_unload = read(MODEL_UNLOAD)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    let language = trimmed(read(LANGUAGE));
    let input_device = trimmed(read(INPUT_DEVICE));
    let formatter = read(FORMATTER)
        .and_then(|json| serde_json::from_str::<LegacyFormatConfig>(&json).ok())
        .map_or_default(|config| formatter_from(config, secrets));

    Imported {
        file: SettingsFile {
            hotkeys,
            model,
            model_unload,
            language,
            input_device,
            formatter,
            ..SettingsFile::default()
        },
        sources,
    }
}

/// A key that cannot be moved into the store is dropped rather than written
/// back to disk; the user re-enters it.
fn formatter_from(config: LegacyFormatConfig, secrets: &Secrets) -> FormatterSettings {
    let endpoints = config
        .profiles
        .into_iter()
        .map(|(provider, profile)| {
            let key = profile.api_key.trim();
            if !key.is_empty() {
                if let Err(e) = secrets.set_api_key(ApiKey::Formatter(&provider), key) {
                    log::error!("{e}");
                }
            }
            let endpoint = Endpoint {
                base_url: profile.base_url,
                model: profile.model,
            };
            (provider, endpoint)
        })
        .collect();
    FormatterSettings {
        enabled: config.enabled,
        provider: config.provider,
        endpoints,
    }
}
