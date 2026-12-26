//! Models on disk and the downloads that put them there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio_util::sync::CancellationToken;

use crate::mirror::{self, Committed, Patch, Slice, Store};
use crate::settings::Settings;
use crate::sync::lock_recovering;

use super::cache::EngineCache;
use super::catalog::{self, ModelEntry};
use super::downloader::{download_model, DownloadError};
use super::language::announce_language;

/// How many models may transfer at once. Extras wait in `Queued` rather than
/// being refused, so the user can line several up and walk away.
pub const MAX_CONCURRENT_DOWNLOADS: usize = 3;

/// Why a model cannot be deleted while a recording holds it.
pub const MODEL_IN_USE: &str = "That model is in use by a recording. Try again when it finishes.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum DownloadStatus {
    Queued,
    Running,
    Error,
}

/// A model download as the windows see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub status: DownloadStatus,
    pub progress: u8,
    pub error: Option<String>,
}

/// What the server has, in the shapes its own windows show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryState {
    /// Catalog id of the model it transcribes with; `None` while it has none.
    pub selected: Option<String>,
    pub models: Vec<DownloadedModel>,
    pub downloads: Vec<Download>,
}

/// A model download was cancelled, from any window.
#[derive(Debug, Clone, Serialize, specta::Type, Event)]
pub struct ModelDownloadCancelled {
    pub id: String,
}

#[derive(Clone)]
struct DownloadEntry {
    status: DownloadStatus,
    progress: u8,
    error: Option<String>,
    /// Awaited alongside the network read, so a cancel interrupts immediately
    /// instead of waiting for the current chunk to finish.
    cancel: Arc<CancellationToken>,
    /// Make the model the active one once it is on disk.
    activate: bool,
}

/// Two entries are the same download only with the same token.
impl PartialEq for DownloadEntry {
    fn eq(&self, other: &Self) -> bool {
        self.status == other.status
            && self.progress == other.progress
            && self.error == other.error
            && self.activate == other.activate
            && Arc::ptr_eq(&self.cancel, &other.cancel)
    }
}

#[derive(Clone, Default, PartialEq)]
struct Entries(HashMap<String, DownloadEntry>);

impl Entries {
    fn list(&self) -> Vec<Download> {
        self.0
            .iter()
            .map(|(id, e)| Download {
                id: id.clone(),
                status: e.status,
                progress: e.progress,
                error: e.error.clone(),
            })
            .collect()
    }
}

impl Slice for Entries {
    fn patch(&self) -> Patch {
        Patch::Downloads(self.list())
    }
}

/// Every download in flight or waiting, keyed by model id. Success and cancel
/// remove the entry; the file on disk is the truth for what is installed.
pub struct Downloads {
    entries: Store<Entries>,
    permits: Arc<tokio::sync::Semaphore>,
}

impl Downloads {
    pub fn new() -> Self {
        Self {
            entries: Store::new(Entries::default()),
            permits: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_DOWNLOADS)),
        }
    }

    fn edit(&self, id: &str, change: impl FnOnce(&mut DownloadEntry)) {
        self.entries.set(|entries| {
            if let Some(entry) = entries.0.get_mut(id) {
                change(entry);
            }
        });
    }

    /// Registers a queued download, returning its cancel token. A model already
    /// queued or running keeps its entry (gaining `activate` if asked) and
    /// returns `None`.
    pub fn enqueue(&self, id: &str, activate: bool) -> Option<CancellationToken> {
        let mut queued = None;
        self.entries.set(|entries| {
            if let Some(entry) = entries
                .0
                .get_mut(id)
                .filter(|e| e.status != DownloadStatus::Error)
            {
                entry.activate |= activate;
                return;
            }
            let cancel = CancellationToken::new();
            entries.0.insert(
                id.to_string(),
                DownloadEntry {
                    status: DownloadStatus::Queued,
                    progress: 0,
                    error: None,
                    cancel: Arc::new(cancel.clone()),
                    activate,
                },
            );
            queued = Some(cancel);
        });
        queued
    }

    pub fn activates(&self, id: &str) -> bool {
        self.entries
            .read(|e| e.0.get(id).is_some_and(|e| e.activate))
    }

    pub fn set_running(&self, id: &str) {
        self.edit(id, |e| e.status = DownloadStatus::Running);
    }

    pub fn set_progress(&self, id: &str, pct: u8) {
        self.edit(id, |e| e.progress = pct);
    }

    pub fn set_error(&self, id: &str, msg: String) {
        self.edit(id, |e| {
            e.status = DownloadStatus::Error;
            e.error = Some(msg);
        });
    }

    pub fn remove(&self, id: &str) {
        self.entries.set(|entries| {
            entries.0.remove(id);
        });
    }

    /// Trips the cancel token, if this model has an entry to cancel.
    pub fn cancel(&self, id: &str) -> bool {
        self.entries.read(|entries| match entries.0.get(id) {
            Some(e) if e.status != DownloadStatus::Error => {
                e.cancel.cancel();
                true
            }
            _ => false,
        })
    }

    pub fn committed(&self) -> Committed {
        self.entries.committed()
    }
}

/// A model on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedModel {
    pub variant: String,
    pub display_name: String,
    pub size_bytes: u64,
}

impl DownloadedModel {
    pub fn of(entry: &ModelEntry, size_bytes: u64) -> Self {
        Self {
            variant: entry.id.clone(),
            display_name: entry.display_name.clone(),
            size_bytes,
        }
    }
}

#[derive(Clone, PartialEq)]
struct OnDisk(Vec<DownloadedModel>);

impl OnDisk {
    /// In catalog order, so the least capable model comes first.
    fn scan(models_dir: &Path) -> Self {
        let found = catalog::all()
            .iter()
            .filter_map(|entry| {
                let size_bytes = models_dir.join(&entry.filename).metadata().ok()?.len();
                Some(DownloadedModel::of(entry, size_bytes))
            })
            .collect();
        Self(found)
    }

    fn ids(&self) -> Vec<String> {
        self.0.iter().map(|model| model.variant.clone()).collect()
    }
}

impl Slice for OnDisk {
    fn patch(&self) -> Patch {
        Patch::Models(self.0.clone())
    }
}

/// The model files, and the downloads that add them. Which one is active is a
/// setting, kept by `Settings`, which hears of every change on disk.
pub struct ModelLibrary {
    models_dir: PathBuf,
    on_disk: Store<OnDisk>,
    downloads: Arc<Downloads>,
    changing: Mutex<()>,
}

impl ModelLibrary {
    pub fn new(models_dir: PathBuf) -> Self {
        Self {
            on_disk: Store::new(OnDisk::scan(&models_dir)),
            models_dir,
            downloads: Arc::new(Downloads::new()),
            changing: Mutex::default(),
        }
    }

    /// Look at the model files again. Dev and release share them and neither
    /// hears the other, so this runs before anything that depends on them. If
    /// that changes which model is active, the engine follows.
    pub fn rescan(&self, app: &AppHandle) -> Committed {
        let _changing = lock_recovering(&self.changing);
        let settings = app.state::<Settings>();
        let before = settings.active_model();
        let committed = self.scan(&settings);
        if settings.active_model().id != before.id {
            Self::load_active(app);
        }
        committed
    }

    /// Publish what is on disk now, with the active model it leads to.
    fn scan(&self, settings: &Settings) -> Committed {
        mirror::atomic(|| {
            let committed = self
                .on_disk
                .set(|on_disk| *on_disk = OnDisk::scan(&self.models_dir));
            settings.set_on_disk(self.ids_on_disk());
            committed
        })
    }

    /// Ids of the models on disk, least capable first.
    pub fn ids_on_disk(&self) -> Vec<String> {
        self.on_disk.read(OnDisk::ids)
    }

    pub fn dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn path(&self, entry: &ModelEntry) -> PathBuf {
        self.models_dir.join(&entry.filename)
    }

    pub fn is_downloaded(&self, entry: &ModelEntry) -> bool {
        self.path(entry).exists()
    }

    /// The active model, unless none is on disk.
    pub fn usable(&self, settings: &Settings) -> Option<&'static ModelEntry> {
        Some(settings.active_model()).filter(|entry| self.is_downloaded(entry))
    }

    /// `usable` after a fresh look at the disk, off the runtime.
    pub async fn find_usable(app: &AppHandle) -> Option<&'static ModelEntry> {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let library = app.state::<Self>();
            library.rescan(&app);
            library.usable(&app.state::<Settings>())
        })
        .await
        .unwrap_or_else(|e| {
            log::error!("could not look at the models on disk: {e}");
            None
        })
    }

    /// This PC's models as it tells them to others.
    pub fn state(&self, settings: &Settings) -> LibraryState {
        LibraryState {
            selected: self.usable(settings).map(|entry| entry.id.clone()),
            models: self.on_disk.read(|on_disk| on_disk.0.clone()),
            downloads: self.downloads.entries.read(Entries::list),
        }
    }

    pub fn cancel_download(&self, id: &str) {
        self.downloads.cancel(id);
    }

    /// Make `entry` the active model and warm it in the background, so the
    /// first recording after a switch isn't stalled by the load.
    pub fn select(
        &self,
        app: &AppHandle,
        entry: &ModelEntry,
    ) -> std::io::Result<Option<Committed>> {
        let _changing = lock_recovering(&self.changing);
        if !self.is_downloaded(entry) {
            return Ok(None);
        }
        let settings = app.state::<Settings>();
        let (committed, reset) = mirror::atomic(|| {
            self.scan(&settings);
            settings.select_model(Some(entry))
        })?;
        announce_language(app, reset);
        Self::load_active(app);
        Ok(Some(committed))
    }

    /// Swap the engine for the model active now.
    fn load_active(app: &AppHandle) {
        app.state::<EngineCache>().unload();
        EngineCache::warm(app);
    }

    /// Publish a model now on disk in one commit with the end of its download
    /// and the switch it asked for, so no window sees one without the others.
    fn complete(app: &AppHandle, downloads: &Downloads, entry: &ModelEntry) {
        let library = app.state::<Self>();
        let settings = app.state::<Settings>();
        let _changing = lock_recovering(&library.changing);
        let id = entry.id.as_str();
        let activate = downloads.activates(id);
        let before = settings.active_model();
        let completed = mirror::atomic(|| {
            library.scan(&settings);
            if !library.is_downloaded(entry) {
                return Err("The downloaded file is no longer available.".to_string());
            }
            let reset = if activate {
                let (_, reset) = settings
                    .select_model(Some(entry))
                    .map_err(|e| format!("Downloaded, but could not switch to it: {e}"))?;
                reset
            } else {
                false
            };
            downloads.remove(id);
            Ok(reset)
        });
        match completed {
            Ok(reset) => announce_language(app, reset),
            Err(message) => downloads.set_error(id, message),
        }
        // The first model on disk was already the one to download.
        let active = settings.active_model();
        if active.id != before.id || active.id == id {
            Self::load_active(app);
        }
    }

    /// Delete a downloaded model. Deleting the active one switches to the best
    /// model left on disk, or to none, in the same commit as the model list.
    /// Fails with `ResourceBusy` while a recording is using the active model.
    pub fn delete(&self, app: &AppHandle, entry: &ModelEntry) -> std::io::Result<Committed> {
        let _changing = lock_recovering(&self.changing);
        let settings = app.state::<Settings>();
        let active = settings.active_model().id == entry.id;
        // A loaded model's file is memory-mapped, and Windows cannot delete a
        // mapped file: release the engine first.
        if active && !app.state::<EngineCache>().unload_unless_recording() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                MODEL_IN_USE,
            ));
        }
        std::fs::remove_file(self.path(entry))?;
        let (committed, selected) = mirror::atomic(|| {
            // Before the scan, which would already move off the deleted model
            // and hide the switch from the language check.
            let selected = active.then(|| {
                let ids = self.ids_on_disk();
                let next = ids.iter().rfind(|id| **id != entry.id);
                settings.select_model(next.and_then(|id| catalog::find(id)))
            });
            (self.scan(&settings), selected)
        });
        if let Some(selected) = selected {
            let (_, reset) = selected?;
            announce_language(app, reset);
            Self::load_active(app);
        }
        Ok(committed)
    }

    /// Fetch a model in the background. Beyond `MAX_CONCURRENT_DOWNLOADS` it
    /// waits in `Queued`. With `activate`, it becomes the active model only
    /// once on disk, so the choice never points at a missing file. Returns the
    /// download list's revision once the download is queued or done.
    pub fn start_download(
        &self,
        app: &AppHandle,
        entry: &'static ModelEntry,
        activate: bool,
    ) -> Committed {
        // Already in flight: it keeps its entry and its progress.
        let Some(cancel) = self.downloads.enqueue(&entry.id, activate) else {
            return self.downloads.committed();
        };
        // Already on disk: the entry just queued ends at once.
        if self.is_downloaded(entry) {
            Self::complete(app, &self.downloads, entry);
            return self.downloads.committed();
        }

        let downloads = Arc::clone(&self.downloads);
        let models_dir = self.models_dir.clone();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let id = entry.id.clone();
            let cancelled = |downloads: &Downloads| {
                downloads.remove(&id);
                let _ = ModelDownloadCancelled { id: id.clone() }.emit(&app);
            };
            let permit = tokio::select! {
                p = Arc::clone(&downloads.permits).acquire_owned() => p,
                () = cancel.cancelled() => return cancelled(&downloads),
            };
            let Ok(_permit) = permit else { return };

            downloads.set_running(&id);
            match download_model(&models_dir, entry, &downloads, cancel).await {
                Ok(()) => {
                    let completed_downloads = Arc::clone(&downloads);
                    if let Err(e) = tauri::async_runtime::spawn_blocking(move || {
                        Self::complete(&app, &completed_downloads, entry);
                    })
                    .await
                    {
                        log::error!("could not publish the downloaded model: {e}");
                        downloads.set_error(
                            &id,
                            "Downloaded, but could not refresh the model list.".to_string(),
                        );
                    }
                }
                Err(DownloadError::Cancelled) => cancelled(&downloads),
                Err(DownloadError::Failed(error)) => downloads.set_error(&id, error),
            }
        });
        self.downloads.committed()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/models/library.rs"]
mod tests;
