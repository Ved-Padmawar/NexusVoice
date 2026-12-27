//! Speech cleanup: takes out fillers, false starts and corrected words, with a
//! small English-only model on this PC. Off by default; its model is
//! downloaded when it is turned on.
//!
//! - `tagger`: the model, from text to text.
//! - `words`, `tokenizer`, `network`, `crf`, `safety`, `render`: its steps.

mod crf;
mod network;
mod render;
mod safety;
mod tagger;
mod tokenizer;
mod words;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use crate::mirror::{Committed, Patch, Slice, Store};
use crate::models::downloader::{
    describe_io, download_file, verified, DownloadError, DownloadLock,
};
use crate::models::language::primary_of;
use crate::models::transcript::strip_leading_dashes;
use crate::settings::Settings;
use crate::sync::lock_recovering;

use super::remove_fillers;
use tagger::{Style, Tagger};

const FILE: &str = "speech-cleanup-3.zip";
const URL: &str = "https://github.com/anomalyco/hex/releases/download/model-cleanup-tagger-3/HexCleanupTagger-3-onnx.zip";
const SIZE: u64 = 26_975_342;
const SHA256: &str = "e8e468e3e36b45a0c62f6aab136a49ecb0de451e43690f02bffe5303140c42ce";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "state", content = "value", rename_all = "camelCase")]
pub enum CleanupModel {
    Absent,
    Downloading(u8),
    /// Why, fit to show.
    Failed(String),
    Ready,
}

impl Slice for CleanupModel {
    fn patch(&self) -> Patch {
        Patch::Cleanup(self.clone())
    }
}

/// A transcript as it came from the speech model.
pub struct Spoken<'a> {
    pub text: &'a str,
    pub language: Option<&'a str>,
    /// The speech model's family, see [`crate::models::catalog::ModelEntry`].
    pub family: &'a str,
    pub vocabulary: &'a [String],
}

struct Loaded {
    tagger: Arc<Tagger>,
    used_at: Instant,
}

pub struct Cleanup {
    path: PathBuf,
    model: Store<CleanupModel>,
    cancel: Mutex<CancellationToken>,
    /// Loaded by the first recording that needs it.
    loaded: Mutex<Option<Loaded>>,
}

impl Cleanup {
    pub fn new(models_dir: &Path) -> Self {
        let path = models_dir.join(FILE);
        let model = if path.exists() {
            CleanupModel::Ready
        } else {
            CleanupModel::Absent
        };
        Self {
            path,
            model: Store::new(model),
            cancel: Mutex::default(),
            loaded: Mutex::default(),
        }
    }

    /// Download the model, or stop that and give its memory back, as the
    /// setting asks.
    pub fn follow_setting(app: &AppHandle) {
        let cleanup = app.state::<Self>();
        if !app.state::<Settings>().clean_speech() {
            lock_recovering(&cleanup.cancel).cancel();
            cleanup.unload();
            return;
        }
        let mut start = false;
        cleanup.model.set(|model| {
            start = matches!(model, CleanupModel::Absent | CleanupModel::Failed(_));
            if start {
                *model = CleanupModel::Downloading(0);
            }
        });
        if !start {
            return;
        }
        let cancel = CancellationToken::new();
        *lock_recovering(&cleanup.cancel) = cancel.clone();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let cleanup = app.state::<Self>();
            let end = match cleanup.download(&cancel).await {
                Ok(()) => CleanupModel::Ready,
                Err(DownloadError::Cancelled) => {
                    cleanup.model.set(|model| *model = CleanupModel::Absent);
                    // It may have been turned on again before this one stopped.
                    Self::follow_setting(&app);
                    return;
                }
                Err(DownloadError::Failed(message)) => {
                    log::warn!("the cleanup model was not downloaded: {message}");
                    CleanupModel::Failed(message)
                }
            };
            cleanup.model.set(|model| *model = end);
        });
    }

    /// The file takes its name only once it is whole, so one with that name
    /// always is.
    async fn download(&self, cancel: &CancellationToken) -> Result<(), DownloadError> {
        let folder = self
            .path
            .parent()
            .expect("the file is in the models folder");
        let _lock = DownloadLock::acquire(folder, FILE)?;
        let unchecked = self.path.with_extension("download");
        let report = |percent| {
            self.model
                .set(|model| *model = CleanupModel::Downloading(percent))
        };
        download_file(URL, &unchecked, cancel, SIZE, |percent| {
            report(percent);
        })
        .await?;
        if !verified(&unchecked, SHA256) {
            let _ = std::fs::remove_file(&unchecked);
            return Err("The download was damaged. Try again.".to_string().into());
        }
        std::fs::rename(&unchecked, &self.path).map_err(|e| describe_io(&e).into())
    }

    /// Load the model while the user speaks, so their text doesn't wait for it.
    pub fn warm(app: &AppHandle) {
        let settings = app.state::<Settings>();
        if settings.clean_speech() && settings.speaks_english() {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || app.state::<Self>().tagger());
        }
    }

    pub fn delete(&self) -> std::io::Result<Committed> {
        let mut loaded = lock_recovering(&self.loaded);
        std::fs::remove_file(&self.path)?;
        *loaded = None;
        Ok(self.model.set(|model| *model = CleanupModel::Absent))
    }

    fn unload(&self) {
        *lock_recovering(&self.loaded) = None;
    }

    /// Unload the model if `idle_too_long` says so of the time since it was
    /// last used. Whether one was unloaded.
    pub fn unload_if(&self, idle_too_long: impl FnOnce(Duration) -> bool) -> bool {
        lock_recovering(&self.loaded)
            .take_if(|loaded| idle_too_long(loaded.used_at.elapsed()))
            .is_some()
    }

    /// `None` until the model is downloaded, or when it won't load.
    fn tagger(&self) -> Option<Arc<Tagger>> {
        let mut loaded = lock_recovering(&self.loaded);
        if loaded.is_none() && self.model.read(|model| *model == CleanupModel::Ready) {
            let started = Instant::now();
            let read = std::fs::read(&self.path)
                .map_err(|e| e.to_string())
                .and_then(|archive| Tagger::load(&archive));
            match read {
                Ok(tagger) => {
                    log::info!("cleanup model loaded in {:?}", started.elapsed());
                    *loaded = Some(Loaded {
                        tagger: Arc::new(tagger),
                        used_at: Instant::now(),
                    });
                }
                Err(e) => {
                    log::error!("the cleanup model won't load: {e}");
                    let _ = std::fs::remove_file(&self.path);
                    let message = "The cleanup model is damaged. Download it again.".to_string();
                    self.model
                        .set(|model| *model = CleanupModel::Failed(message));
                }
            }
        }
        let loaded = loaded.as_mut()?;
        loaded.used_at = Instant::now();
        Some(Arc::clone(&loaded.tagger))
    }

    /// `spoken` cleaned up by the model if it is turned on and the text is
    /// known to be English, then as [`plain`] does it. Blocks, for as long as
    /// loading the model takes.
    pub fn clean(&self, settings: &Settings, spoken: &Spoken) -> String {
        let english = spoken.language.is_some_and(|code| primary_of(code) == "en");
        let cleaned = (settings.clean_speech() && english)
            .then(|| self.tag(spoken))
            .flatten();
        plain(cleaned.as_deref().unwrap_or(spoken.text), spoken.language)
    }

    fn tag(&self, spoken: &Spoken) -> Option<String> {
        let started = Instant::now();
        let tagger = self.tagger()?;
        let style = if spoken.family == "parakeet" {
            Style::Parakeet
        } else {
            Style::Punctuated
        };
        match tagger.clean(strip_leading_dashes(spoken.text), style, spoken.vocabulary) {
            Ok(cleaned) => {
                log::info!("speech cleaned up in {:?}", started.elapsed());
                Some(cleaned)
            }
            Err(e) => {
                log::warn!("speech not cleaned up: {e}");
                None
            }
        }
    }
}

/// `text` without its filler words, in any language.
pub fn plain(text: &str, language: Option<&str>) -> String {
    remove_fillers(strip_leading_dashes(text), language)
}
