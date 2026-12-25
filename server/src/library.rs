//! The models on disk, their downloads, and the one engine loaded at a time.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::models::catalog::{self, ModelEntry};
use crate::models::downloader::{clean_stale_parts, download_model, DownloadError};
use crate::models::TranscriptionEngine;
use crate::protocol::{EngineStatus, ModelStatus, RemoteModel, ServerState};
use crate::sync::lock_recovering;
use tokio::sync::{watch, OwnedMutexGuard};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::settings::Settings;

/// The engine, held for one dictation or one model change.
pub type EngineTurn = OwnedMutexGuard<Option<Arc<TranscriptionEngine>>>;

pub struct Library {
    data_dir: PathBuf,
    models_dir: PathBuf,
    settings: Settings,
    state: watch::Sender<ServerState>,
    downloads: Mutex<HashMap<&'static str, CancellationToken>>,
    /// Dictations and model changes take turns on it, first come first served.
    engine: Arc<tokio::sync::Mutex<Option<Arc<TranscriptionEngine>>>>,
}

impl Library {
    pub fn open(data_dir: PathBuf, settings: Settings) -> io::Result<Arc<Self>> {
        let models_dir = data_dir.join("models");
        std::fs::create_dir_all(&models_dir)?;
        clean_stale_parts(&models_dir);
        let models = catalog::all()
            .iter()
            .map(|entry| RemoteModel {
                id: entry.id.clone(),
                status: if models_dir.join(&entry.filename).exists() {
                    ModelStatus::Downloaded
                } else {
                    ModelStatus::Absent
                },
            })
            .collect();
        let state = ServerState {
            models,
            selected: settings.model(),
            engine: EngineStatus::Idle,
        };
        Ok(Arc::new(Self {
            data_dir,
            models_dir,
            settings,
            state: watch::Sender::new(state),
            downloads: Mutex::default(),
            engine: Arc::default(),
        }))
    }

    /// The state now, and a wake-up for every later change.
    pub fn watch(&self) -> watch::Receiver<ServerState> {
        self.state.subscribe()
    }

    /// Wait for the engine. Empty when no model is loaded.
    pub async fn engine_turn(&self) -> EngineTurn {
        Arc::clone(&self.engine).lock_owned().await
    }

    /// Load the model selected before the last shutdown.
    pub fn load_selected(self: &Arc<Self>) {
        let Some(id) = self.settings.model() else {
            return;
        };
        if let Err(message) = self.select(&id) {
            log::warn!("could not load {id}: {message}");
            self.set_engine(EngineStatus::Failed { message });
        }
    }

    /// Make a downloaded model the loaded one, in the background. Errors here
    /// and below are fit to show.
    pub fn select(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let entry = find(id)?;
        if !self.models_dir.join(&entry.filename).exists() {
            return Err(format!(
                "{} isn't downloaded on the server.",
                entry.display_name
            ));
        }
        self.save_selection(Some(entry))?;
        let library = Arc::clone(self);
        tokio::spawn(async move { library.load(entry).await });
        Ok(())
    }

    async fn load(&self, entry: &'static ModelEntry) {
        let mut turn = self.engine_turn().await;
        // Another pick came while this one waited; that one's load is queued.
        if !self.is_selected(entry) {
            return;
        }
        if let Some(engine) = turn.as_ref().filter(|engine| engine.entry.id == entry.id) {
            let backend = engine.backend();
            self.set_engine(EngineStatus::Ready { backend });
            return;
        }
        self.set_engine(EngineStatus::Loading);
        let (data_dir, models_dir) = (self.data_dir.clone(), self.models_dir.clone());
        let status = spawn_blocking(move || {
            // Freed first, so the GPU never holds two models.
            *turn = None;
            match TranscriptionEngine::new(&models_dir, &data_dir, entry) {
                Ok(engine) => {
                    let backend = engine.backend();
                    *turn = Some(Arc::new(engine));
                    EngineStatus::Ready { backend }
                }
                Err(message) => EngineStatus::Failed { message },
            }
        })
        .await
        .unwrap_or_else(|e| {
            log::error!("engine load task failed: {e}");
            EngineStatus::Failed {
                message: "Loading the model failed. Please try again.".to_string(),
            }
        });
        if self.is_selected(entry) {
            self.set_engine(status);
        }
    }

    /// Republish the backend, which a GPU failure during a dictation changes.
    pub fn refresh_backend(&self, engine: &TranscriptionEngine) {
        let now = engine.backend();
        self.state
            .send_if_modified(|state| match &mut state.engine {
                EngineStatus::Ready { backend } if *backend != now => {
                    *backend = now;
                    true
                }
                _ => false,
            });
    }

    /// Fetch a model in the background, and select it if none is. One already
    /// on its way is left alone.
    pub fn download(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let entry = find(id)?;
        let cancel = {
            let mut downloads = lock_recovering(&self.downloads);
            if downloads.contains_key(entry.id.as_str()) {
                return Ok(());
            }
            let cancel = CancellationToken::new();
            downloads.insert(&entry.id, cancel.clone());
            self.set_status(entry, ModelStatus::Downloading { percent: 0 });
            cancel
        };
        let library = Arc::clone(self);
        tokio::spawn(async move {
            let result = download_model(&library.models_dir, entry, &cancel, |percent| {
                library.set_status(entry, ModelStatus::Downloading { percent });
            })
            .await;
            let status = match result {
                Ok(()) => ModelStatus::Downloaded,
                Err(DownloadError::Cancelled) => ModelStatus::Absent,
                Err(DownloadError::Failed(message)) => ModelStatus::DownloadFailed { message },
            };
            // Together, so a new download of it can't start in between.
            let mut downloads = lock_recovering(&library.downloads);
            downloads.remove(entry.id.as_str());
            let first =
                status == ModelStatus::Downloaded && library.state.borrow().selected.is_none();
            library.set_status(entry, status);
            if first {
                if let Err(message) = library.select(&entry.id) {
                    log::warn!("could not select {}: {message}", entry.id);
                }
            }
        });
        Ok(())
    }

    pub fn cancel_download(&self, id: &str) {
        if let Some(cancel) = lock_recovering(&self.downloads).get(id) {
            cancel.cancel();
        }
    }

    /// Delete a model's file. The selected one is unloaded first, once any
    /// dictation in progress ends, and leaves none selected.
    pub async fn delete(&self, id: &str) -> Result<(), String> {
        let entry = find(id)?;
        let mut turn = self.engine_turn().await;
        if self.is_selected(entry) {
            self.save_selection(None)?;
            self.set_engine(EngineStatus::Idle);
        }
        let path = self.models_dir.join(&entry.filename);
        spawn_blocking(move || {
            // A loaded model's file is memory-mapped, and Windows cannot delete
            // a mapped file.
            if turn.as_ref().is_some_and(|e| e.entry.id == entry.id) {
                *turn = None;
            }
            std::fs::remove_file(path)
        })
        .await
        .map_err(io::Error::other)
        .flatten()
        .map_err(|e| {
            log::warn!("could not delete {}: {e}", entry.id);
            format!("Couldn't delete {}.", entry.display_name)
        })?;
        self.set_status(entry, ModelStatus::Absent);
        Ok(())
    }

    fn is_selected(&self, entry: &ModelEntry) -> bool {
        self.state.borrow().selected.as_deref() == Some(entry.id.as_str())
    }

    fn save_selection(&self, entry: Option<&ModelEntry>) -> Result<(), String> {
        let id = entry.map(|entry| entry.id.as_str());
        self.settings.set_model(id).map_err(|e| {
            log::error!("could not save the selected model: {e}");
            "The server couldn't save its settings.".to_string()
        })?;
        self.state
            .send_modify(|state| state.selected = id.map(str::to_string));
        Ok(())
    }

    fn set_engine(&self, status: EngineStatus) {
        self.state.send_modify(|state| state.engine = status);
    }

    fn set_status(&self, entry: &ModelEntry, status: ModelStatus) {
        self.state.send_modify(|state| {
            if let Some(model) = state.models.iter_mut().find(|m| m.id == entry.id) {
                model.status = status;
            }
        });
    }
}

fn find(id: &str) -> Result<&'static ModelEntry, String> {
    catalog::find(id).ok_or_else(|| format!("The server doesn't know the model \"{id}\"."))
}

#[cfg(test)]
#[path = "../tests/unit/library.rs"]
mod tests;
