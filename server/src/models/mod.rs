//! Speech models: the catalog, downloads, the engine, the CUDA pack, and the
//! audio preprocessing and decode paths that run on them.
//!
//! This and `engine` are the desktop app's own code (`src-tauri/src/models`,
//! `src-tauri/src/engine`), copied so this folder stands alone. Fix a bug in
//! one, and fix it in the other.

pub mod catalog;
pub mod cuda;
pub mod decode;
pub mod downloader;
pub mod engine;
pub mod language;
pub mod preprocess;
pub mod resampler;
pub mod transcript;
pub mod vad;

pub use engine::{Decoded, Pass, TranscriptionEngine};
pub use transcript::TimedSegment;
