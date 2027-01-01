//! The loaded speech engine: built once, reused across recordings, unloaded
//! when the model changes or it idles.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

use crate::engine::{gpu_unavailable, Canceller, EngineState};
use crate::mirror::{Patch, Slice, Store};
use crate::settings::Settings;
use crate::sync::lock_recovering;

use super::library::ModelLibrary;
use super::TranscriptionEngine;

pub type SharedEngine = Arc<TranscriptionEngine>;

/// Dictation's engine, as the windows see it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub state: EngineState,
    /// It runs on the processor because the graphics card failed.
    pub on_cpu: bool,
}

impl Slice for EngineStatus {
    fn patch(&self) -> Patch {
        Patch::Engine(*self)
    }
}

/// Generic over the engine only so tests can install one without a model.
struct Slot<E = SharedEngine> {
    engine: Option<E>,
    state: EngineState,
    /// Bumped by every unload; a load begun under an older value is stale.
    generation: u64,
    /// Each recording using the engine, by the language it started in. Unloading
    /// under one would hand its finalize a different model.
    leases: Vec<Option<String>>,
    /// Only ever set while an engine is loaded.
    unload_pending: bool,
    /// The saved language.
    language: Option<String>,
}

// Derived, it would require `E: Default`, which an engine is not.
impl<E> Default for Slot<E> {
    fn default() -> Self {
        Self {
            engine: None,
            state: EngineState::Off,
            generation: 0,
            leases: Vec::new(),
            unload_pending: false,
            language: None,
        }
    }
}

/// What an unload request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unload {
    Released,
    NothingLoaded,
    /// A recording holds the engine; it is released when the recording ends.
    Deferred,
}

/// Changes waiting for the recordings in progress to finish.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Deferred {
    pub model: bool,
    pub language: bool,
}

impl<E> Slot<E> {
    /// A recording in `language` starts using the engine.
    fn lease(&mut self, language: Option<String>) {
        self.language.clone_from(&language);
        self.leases.push(language);
    }

    /// A recording in `language` ended; applies an unload that waited on it.
    fn release(&mut self, language: Option<&str>) {
        if let Some(i) = self.leases.iter().position(|l| l.as_deref() == language) {
            self.leases.swap_remove(i);
        }
        if self.unload_pending && self.unload() == Unload::Released {
            log::info!("unloaded the engine the finished recording was using");
        }
    }

    fn deferred(&self) -> Deferred {
        Deferred {
            model: self.unload_pending,
            language: self.leases.iter().any(|l| *l != self.language),
        }
    }

    /// Unload, and void any load in flight: it may be building the old model.
    fn supersede(&mut self) -> Unload {
        self.generation += 1;
        self.unload()
    }

    /// Install `engine` unless the slot was superseded since its load began.
    fn install(&mut self, engine: E, generation: u64) -> bool {
        if self.generation != generation {
            return false;
        }
        self.engine = Some(engine);
        self.state = EngineState::Ready;
        true
    }

    /// The loaded engine replaces its worker. While it still warms up, the
    /// load speaks for it.
    fn worker_changed(&mut self, state: EngineState) {
        if self.engine.is_some() {
            self.state = state;
        }
    }

    /// Deferred only while a recording holds a loaded engine.
    fn unload(&mut self) -> Unload {
        if self.engine.is_some() && !self.leases.is_empty() {
            self.unload_pending = true;
            return Unload::Deferred;
        }
        match self.clear() {
            Some(_) => Unload::Released,
            None => Unload::NothingLoaded,
        }
    }

    /// Drop the engine, and the unload that waited on it.
    fn clear(&mut self) -> Option<E> {
        self.unload_pending = false;
        let engine = self.engine.take();
        // With none loaded, a load may be running.
        if engine.is_some() {
            self.state = EngineState::Off;
        }
        engine
    }

    /// `supersede`, but refused, with nothing queued, while a recording holds the engine.
    fn supersede_unless_leased(&mut self) -> bool {
        if !self.leases.is_empty() {
            return false;
        }
        self.supersede();
        true
    }
}

pub struct EngineCache {
    models_dir: PathBuf,
    /// Where engine workers find the CUDA pack.
    app_data_dir: PathBuf,
    shared: Arc<Shared>,
    /// Serializes loading, so two callers racing an empty slot build one engine.
    loading: tokio::sync::Mutex<()>,
    used_at: Mutex<Instant>,
}

/// What leases and the engine's own reports reach too.
struct Shared {
    slot: Mutex<Slot>,
    /// Signalled when a lease drops.
    released: tokio::sync::Notify,
    deferred: watch::Sender<Deferred>,
    status: Store<EngineStatus>,
}

impl Shared {
    /// Change the slot, and announce it to recordings and the windows.
    fn edit<R>(&self, change: impl FnOnce(&mut Slot) -> R) -> R {
        let result = {
            let mut slot = lock_recovering(&self.slot);
            let result = change(&mut slot);
            let now = slot.deferred();
            self.deferred
                .send_if_modified(|seen| std::mem::replace(seen, now) != now);
            result
        };
        // Read under the status's lock, so a late edit never sends an older state.
        self.status.set(|status| {
            let slot = lock_recovering(&self.slot);
            status.state = slot.state;
            if let (EngineState::Ready, Some(engine)) = (slot.state, &slot.engine) {
                status.on_cpu = gpu_unavailable() && engine.backend() == "cpu";
            }
        });
        result
    }
}

/// Holds the engine for one recording, which keeps the language it started
/// with. Dropping it applies an unload requested meanwhile.
pub struct EngineLease {
    shared: Arc<Shared>,
    language: Option<String>,
}

impl EngineLease {
    /// The saved language when the recording started.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }
}

impl Drop for EngineLease {
    fn drop(&mut self) {
        let language = self.language.as_deref();
        self.shared.edit(|slot| slot.release(language));
        self.shared.released.notify_waiters();
    }
}

impl EngineCache {
    pub fn new(models_dir: PathBuf, app_data_dir: PathBuf) -> Self {
        Self {
            models_dir,
            app_data_dir,
            shared: Arc::new(Shared {
                slot: Mutex::default(),
                released: tokio::sync::Notify::new(),
                deferred: watch::Sender::new(Deferred::default()),
                status: Store::new(EngineStatus::default()),
            }),
            loading: tokio::sync::Mutex::new(()),
            used_at: Mutex::new(Instant::now()),
        }
    }

    /// Hold the engine for a recording in the saved language.
    pub fn lease(&self, settings: &Settings) -> EngineLease {
        // Under the slot lock, like `apply_language`, so a save can't land in between.
        let language = self.shared.edit(|slot| {
            let language = settings.language();
            slot.lease(language.clone());
            language
        });
        EngineLease {
            shared: Arc::clone(&self.shared),
            language,
        }
    }

    /// What the recordings in progress keep from before a change.
    pub fn deferred(&self) -> Deferred {
        lock_recovering(&self.shared.slot).deferred()
    }

    /// Wakes whenever `deferred` changes.
    pub fn watch_deferred(&self) -> watch::Receiver<Deferred> {
        self.shared.deferred.subscribe()
    }

    /// Returns once no unload waits on a recording. Until then the slot still
    /// holds the superseded engine, and a load would just return it.
    async fn superseded_released(&self) {
        loop {
            let released = self.shared.released.notified();
            tokio::pin!(released);
            // Registered before the check, so a lease dropping in between still wakes us.
            released.as_mut().enable();
            if !lock_recovering(&self.shared.slot).unload_pending {
                return;
            }
            released.await;
        }
    }

    /// The engine if one is loaded; never starts a load.
    pub fn loaded(&self) -> Option<SharedEngine> {
        lock_recovering(&self.shared.slot).engine.clone()
    }

    /// Get the engine, loading the active model if none is. Fails when no
    /// model is on disk, and while a server transcribes instead.
    ///
    /// Load, GPU init and warmup take seconds, so they run on a blocking
    /// thread with no lock held; blocking the runtime would stall every
    /// command.
    /// A model switch mid-load drops the stale engine and loads the new pick.
    pub async fn get_or_load(&self, settings: &Settings) -> Result<SharedEngine, String> {
        self.touch();
        if let Some(engine) = self.loaded() {
            return Ok(engine);
        }
        let _loading = self.loading.lock().await;
        loop {
            if settings.uses_server() {
                return Err("The server transcribes, so no model is loaded here.".to_string());
            }
            let generation = match self.loaded_or_generation() {
                Ok(engine) => return Ok(engine),
                Err(generation) => generation,
            };
            self.shared.edit(|slot| slot.state = EngineState::Loading);
            let engine = self.build(settings).await.inspect_err(|_| {
                self.shared.edit(|slot| slot.state = EngineState::Off);
            })?;
            let engine = Arc::new(engine);
            if !self
                .shared
                .edit(|slot| slot.install(Arc::clone(&engine), generation))
            {
                log::info!("model changed while loading; loading the new selection");
                continue;
            }
            return Ok(engine);
        }
    }

    /// The loaded engine, or the generation a load starting now runs under.
    fn loaded_or_generation(&self) -> Result<SharedEngine, u64> {
        let slot = lock_recovering(&self.shared.slot);
        slot.engine.clone().ok_or(slot.generation)
    }

    /// Build the active model's engine off the runtime.
    async fn build(&self, settings: &Settings) -> Result<TranscriptionEngine, String> {
        let model = settings.active_model();
        let models_dir = self.models_dir.clone();
        let app_data_dir = self.app_data_dir.clone();
        let shared = Arc::clone(&self.shared);
        tauri::async_runtime::spawn_blocking(move || {
            let canceller = Canceller::default();
            let mark = canceller.mark();
            TranscriptionEngine::new(
                &models_dir,
                &app_data_dir,
                model,
                canceller,
                mark,
                Box::new(move |state| shared.edit(|slot| slot.worker_changed(state))),
            )
        })
        .await
        .map_err(|e| {
            log::error!("engine load task failed: {e}");
            "Loading the model failed. Please try again.".to_string()
        })?
    }

    /// Load the active model in the background. A missing model is not an
    /// error here; recording surfaces that. A mid-recording switch warms once
    /// that recording lets go.
    pub fn warm(app: &AppHandle) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let cache = app.state::<Self>();
            cache.superseded_released().await;
            if ModelLibrary::find_usable(&app).await.is_none() {
                log::info!("engine warmup skipped: no model on disk");
                return;
            }
            let settings = app.state::<Settings>();
            if let Err(e) = cache.get_or_load(&settings).await {
                log::info!("engine warmup skipped: {e}");
            }
        });
    }

    /// Note a newly saved language; recordings in progress keep theirs.
    pub fn apply_language(&self, settings: &Settings) {
        // Read under the slot lock, so concurrent saves apply in order.
        self.shared.edit(|slot| slot.language = settings.language());
    }

    /// Unload now, or once the recordings holding the engine finish. A load in
    /// flight is superseded.
    pub fn unload(&self) -> Unload {
        self.shared.edit(Slot::supersede)
    }

    /// Load the engine again, if one is loaded, once no recording holds it.
    pub async fn reload(app: &AppHandle) {
        let cache = app.state::<Self>();
        if cache.unload() == Unload::NothingLoaded {
            return;
        }
        cache.superseded_released().await;
        if let Err(e) = cache.get_or_load(&app.state::<Settings>()).await {
            log::info!("engine reload skipped: {e}");
        }
    }

    /// Unload now, or refuse while a recording holds the engine; never queues.
    pub fn unload_unless_recording(&self) -> bool {
        self.shared.edit(Slot::supersede_unless_leased)
    }

    pub fn in_use(&self) -> bool {
        !lock_recovering(&self.shared.slot).leases.is_empty()
    }

    /// Defer an idle unload: the engine is in use now.
    pub fn touch(&self) {
        *lock_recovering(&self.used_at) = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        lock_recovering(&self.used_at).elapsed()
    }

    /// Backend the loaded model runs on now; `None` while none is loaded.
    pub fn backend(&self) -> Option<String> {
        self.loaded().map(|engine| engine.backend())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/models/cache.rs"]
mod tests;
