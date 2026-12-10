//! Model catalog: the single source of truth for which models exist.
//!
//! Entries live in `models.json`, baked in at compile time. Adding a model is a
//! JSON edit; only the metadata ships, models download on demand. Speech models
//! and the diarization models meeting mode labels speakers with are separate
//! lists: nothing that picks, ranks or loads speech models sees a diarizer.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Which decode path a model runs through: [`Self::SingleShot`] decodes a whole
/// buffer per call, [`Self::Streaming`] is fed incrementally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Pipeline {
    SingleShot,
    Streaming,
}

/// One catalog entry, deserialized straight from `models.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    /// Stable identifier, also the persisted override value.
    pub id: String,
    pub display_name: String,
    /// Architecture family, which gates family-specific run options.
    pub family: String,
    /// Every path this model supports; some support more than one.
    pub pipelines: Vec<Pipeline>,
    /// Always present in `pipelines`.
    pub default_pipeline: Pipeline,
    pub filename: String,
    pub url: String,
    pub size_bytes: u64,
    pub multilingual: bool,
    /// Codes the model accepts, copied from its GGUF `general.languages`.
    pub languages: Vec<String>,
    /// Capability ordering, ascending. Drives fallback and display order.
    pub tier: u32,
    pub benchmark: Benchmark,
    pub description: String,
    pub detail: String,
}

/// Measured speed and accuracy, the inputs of [`crate::models::provider::recommend`].
#[derive(Debug, Clone, Deserialize)]
pub struct Benchmark {
    /// Times faster than real time on the benchmark GPU.
    pub gpu_xrt: f64,
    /// Times faster than real time on the benchmark CPU.
    pub cpu_xrt: f64,
    /// Error rate in percent, by primary language subtag. Unmeasured
    /// languages are absent.
    pub errors: HashMap<String, f64>,
}

/// A diarization model: who spoke when, no text.
#[derive(Debug, Clone, Deserialize)]
pub struct DiarizerEntry {
    /// Stable identifier, also the persisted selection value.
    pub id: String,
    pub display_name: String,
    /// Architecture family, which names its vendor in the UI.
    pub family: String,
    pub filename: String,
    pub url: String,
    pub size_bytes: u64,
    /// The most speakers it tells apart.
    pub max_speakers: u32,
    pub description: String,
    /// The one the app picks until the user chooses another.
    #[serde(default)]
    pub recommended: bool,
}

/// What a download needs to know about a model file, speech or diarizer.
pub trait ModelFile {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn filename(&self) -> &str;
    fn url(&self) -> &str;
    fn size_bytes(&self) -> u64;
}

macro_rules! model_file {
    ($entry:ty) => {
        impl ModelFile for $entry {
            fn id(&self) -> &str {
                &self.id
            }
            fn display_name(&self) -> &str {
                &self.display_name
            }
            fn filename(&self) -> &str {
                &self.filename
            }
            fn url(&self) -> &str {
                &self.url
            }
            fn size_bytes(&self) -> u64 {
                self.size_bytes
            }
        }
    };
}

model_file!(ModelEntry);
model_file!(DiarizerEntry);

impl ModelEntry {
    /// Whether the whisper run extension may be attached; others reject it.
    pub fn is_whisper(&self) -> bool {
        self.family == "whisper"
    }
}

#[derive(Debug, Deserialize)]
struct Catalog {
    /// Display name per primary language subtag, shared by every model.
    language_names: HashMap<String, String>,
    models: Vec<ModelEntry>,
    diarizers: Vec<DiarizerEntry>,
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

/// # Panics
/// Panics if `models.json` is malformed — it is compiled in, so that is an
/// authoring error, not a runtime condition a caller could handle.
fn catalog() -> &'static Catalog {
    CATALOG.get_or_init(|| {
        let raw = include_str!("models.json");
        let mut catalog: Catalog =
            serde_json::from_str(raw).expect("models.json is malformed — fix the catalog");
        assert!(!catalog.models.is_empty(), "models.json has no entries");
        for m in &catalog.models {
            assert!(
                m.pipelines.contains(&m.default_pipeline),
                "{}: default_pipeline missing from pipelines",
                m.id
            );
        }
        assert!(
            !catalog.diarizers.is_empty(),
            "models.json has no diarizers"
        );
        assert!(
            catalog.diarizers.iter().filter(|d| d.recommended).count() == 1,
            "models.json must mark exactly one diarizer recommended"
        );
        catalog.models.sort_by_key(|m| m.tier);
        catalog
    })
}

/// Every model in the catalog, ascending by [`ModelEntry::tier`].
pub fn all() -> &'static [ModelEntry] {
    &catalog().models
}

pub fn diarizers() -> &'static [DiarizerEntry] {
    &catalog().diarizers
}

/// The diarization model used until the user picks another.
pub fn recommended_diarizer() -> &'static DiarizerEntry {
    diarizers()
        .iter()
        .find(|d| d.recommended)
        .expect("the catalog marks one diarizer recommended")
}

/// Display name for a primary language subtag, e.g. `te` → `Telugu`.
pub fn language_name(primary: &str) -> Option<&'static str> {
    catalog().language_names.get(primary).map(String::as_str)
}

/// Look up an entry by its stable id.
pub fn find(id: &str) -> Option<&'static ModelEntry> {
    all().iter().find(|m| m.id == id)
}

/// Look up a diarization model by its stable id.
pub fn find_diarizer(id: &str) -> Option<&'static DiarizerEntry> {
    diarizers().iter().find(|m| m.id == id)
}

#[cfg(test)]
#[path = "../../tests/unit/models/catalog.rs"]
mod tests;
