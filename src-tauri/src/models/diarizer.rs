//! Speaker diarization: who spoke when, in a worker process of its own.
//!
//! Separate from the speech engine so a meeting's diarizer is loaded only while
//! that meeting is processed. Dropping a [`Diarizer`] ends its worker and frees
//! the model.

use std::path::Path;

use crate::engine::{CancelMark, Canceller, EngineError, ModelInfo, Supervisor, WorkerSpec};
use crate::models::catalog::DiarizerEntry;

/// One stretch of one speaker talking. Turns of different speakers may overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeakerTurn {
    /// 1-based, in order of first appearance.
    pub speaker: u32,
    pub start_ms: i64,
    pub end_ms: i64,
}

pub struct Diarizer {
    supervisor: Supervisor,
}

impl Diarizer {
    /// Load `entry` from `models_dir`, in a worker that finds the CUDA pack in
    /// `app_data_dir`. A cancel through `canceller` after `mark` stops the load.
    pub fn new(
        models_dir: &Path,
        app_data_dir: &Path,
        entry: &'static DiarizerEntry,
        canceller: Canceller,
        mark: CancelMark,
    ) -> Result<Self, String> {
        let model_path = models_dir.join(&entry.filename);
        if !model_path.exists() {
            log::error!("model file missing: {}", model_path.display());
            return Err(format!("{} isn't downloaded.", entry.display_name));
        }

        let exe = crate::engine::worker_exe().map_err(|e| e.to_string())?;
        let (supervisor, info) = Supervisor::start(
            WorkerSpec {
                exe,
                model: model_path,
                app_data_dir: app_data_dir.to_path_buf(),
            },
            canceller,
            mark,
        )
        .map_err(|e| load_failure(entry, &e))?;
        let ModelInfo::Diarizer(diarize) = info.model else {
            return Err(load_failure(entry, &"not a diarization model"));
        };
        log::info!(
            "loaded {} (arch {}, device {}, up to {} speakers)",
            entry.display_name,
            info.arch,
            info.device,
            diarize.max_speakers
        );
        Ok(Self { supervisor })
    }

    /// Label a whole recording of 16 kHz mono samples. The turns are ordered by
    /// start, and none is empty.
    pub fn diarize(
        &self,
        mark: CancelMark,
        samples_16k: &[f32],
    ) -> Result<Vec<SpeakerTurn>, String> {
        match self.supervisor.diarize(mark, samples_16k) {
            Ok(segments) => {
                let mut turns: Vec<SpeakerTurn> = segments
                    .into_iter()
                    .filter(|s| s.t1_ms > s.t0_ms && s.speaker_id > 0)
                    .map(|s| SpeakerTurn {
                        speaker: s.speaker_id.unsigned_abs(),
                        start_ms: s.t0_ms,
                        end_ms: s.t1_ms,
                    })
                    .collect();
                turns.sort_by_key(|t| (t.start_ms, t.speaker));
                Ok(turns)
            }
            Err(EngineError::Cancelled) => Err("Speaker labelling was cancelled.".to_string()),
            Err(e) => {
                log::error!("diarize failed: {e}");
                Err("Speaker labelling failed. Please try again.".to_string())
            }
        }
    }
}

/// The user-facing message for a model that would not load; the engine's own
/// wording stays in the log.
fn load_failure(entry: &DiarizerEntry, cause: &dyn std::fmt::Display) -> String {
    log::error!("failed to load {}: {cause}", entry.display_name);
    format!(
        "Couldn't load {}. The file may be damaged - try downloading it again.",
        entry.display_name
    )
}
