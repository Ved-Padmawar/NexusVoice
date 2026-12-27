//! Unloading the speech and cleanup models after a stretch without dictation,
//! to give their RAM and VRAM back. The next recording loads them again, so its
//! first words wait on the load.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::session::recorder::{Recorder, RecordingStatus};
use crate::settings::Settings;
use crate::text::cleanup::Cleanup;

use super::cache::{EngineCache, Unload};

/// How often the watcher looks at the engine; an unload lands up to this late.
const CHECK_EVERY: Duration = Duration::from_secs(30);

/// When an idle model is unloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ModelUnload {
    #[default]
    Never,
    After2Minutes,
    After5Minutes,
    After10Minutes,
    After15Minutes,
    After1Hour,
}

impl ModelUnload {
    pub const fn timeout(self) -> Option<Duration> {
        match self {
            Self::Never => None,
            Self::After2Minutes => Some(Duration::from_mins(2)),
            Self::After5Minutes => Some(Duration::from_mins(5)),
            Self::After10Minutes => Some(Duration::from_mins(10)),
            Self::After15Minutes => Some(Duration::from_mins(15)),
            Self::After1Hour => Some(Duration::from_hours(1)),
        }
    }

    /// Whether a model idle for `idle` should be unloaded now. Never mid-recording.
    pub fn should_unload(self, idle: Duration, recording: bool) -> bool {
        !recording && self.timeout().is_some_and(|limit| idle >= limit)
    }
}

/// Check periodically and unload each model once it has idled past the
/// configured limit. Each has its own clock: another PC may do the
/// transcribing while this one still cleans up the text.
pub fn spawn_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut ticks = tokio::time::interval(CHECK_EVERY);
        loop {
            ticks.tick().await;
            let engine = app.state::<EngineCache>();
            let policy = app.state::<Settings>().model_unload();
            if policy.should_unload(engine.idle_for(), engine.in_use())
                && engine.unload() == Unload::Released
            {
                log::info!("model unloaded after idling ({policy:?})");
            }
            let recording = app.state::<Recorder>().status() != RecordingStatus::Idle;
            if app
                .state::<Cleanup>()
                .unload_if(|idle| policy.should_unload(idle, recording))
            {
                log::info!("cleanup model unloaded after idling ({policy:?})");
            }
        }
    });
}

#[cfg(test)]
#[path = "../../tests/unit/models/idle.rs"]
mod tests;
