//! Model recommendation.
//!
//! Model metadata lives in [`crate::models::catalog`]; this module ranks the
//! catalog entries on their benchmarks for the user's language and machine,
//! and resolves a persisted override to a catalog id.

use serde::Serialize;

use super::catalog::{self, ModelEntry, Pipeline};
use super::language;

/// Overrides written by versions that stored a size keyword rather than a model
/// id. Mapped on read so an upgrade keeps the user's existing choice.
const LEGACY_OVERRIDES: &[(&str, &str)] = &[
    ("large-full", "whisper-large"),
    ("large", "whisper-large-turbo"),
    ("medium", "whisper-medium"),
    ("small", "whisper-small"),
    ("base", "whisper-base"),
    ("tiny", "whisper-tiny"),
];

/// Resolve a persisted override to a catalog id, translating legacy keywords.
pub fn canonical_override(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    if let Some(entry) = catalog::find(trimmed) {
        return Some(entry.id.as_str());
    }
    LEGACY_OVERRIDES
        .iter()
        .find(|(legacy, _)| *legacy == trimmed)
        .map(|(_, id)| *id)
}

/// The recommendation method of @handy-computer/models 0.5.0
/// (`recommendations.js`, MIT; github.com/handy-computer/models), for one
/// language: the worst-language and auto-switching parts fall away.
mod method {
    /// Waits are for a dictation this long.
    pub const DICTATION_SECONDS: f64 = 30.0;
    /// A model three times as fast may make this share more errors.
    pub const SPEED_TRADE_ERROR_SHARE: f64 = 0.2;
    /// Added to every error, so gaps between low errors count for less.
    pub const ERROR_OFFSET_PERCENT: f64 = 3.0;
    /// Waits under this all count as instant.
    pub const INSTANT_WAIT_SECONDS: f64 = 1.5;
    /// Streaming models type while the user speaks, so get this edge.
    pub const STREAMING_ERROR_DISCOUNT: f64 = 0.05;
    /// Recommended is chosen within this wait.
    pub const OVERALL_MAX_WAIT_SECONDS: f64 = 5.0;
    /// Over this error a model is not usable, while any model is under it.
    pub const MAX_LANGUAGE_ERROR_PERCENT: f64 = 20.0;
    /// Faster is the most accurate model within this wait on the CPU.
    pub const FAST_CPU_MAX_WAIT_SECONDS: f64 = 4.0;
    /// More accurate is the most accurate model within this wait.
    pub const ACCURATE_MAX_WAIT_SECONDS: f64 = 10.0;
}

/// Three picks for one language; one model may hold several.
#[derive(Debug, Clone, Copy)]
pub struct Picks {
    /// The best balance of accuracy and wait.
    pub best: &'static ModelEntry,
    /// The most accurate model that is quick even without a GPU.
    pub fast: &'static ModelEntry,
    /// The most accurate model whose wait is still bearable.
    pub accurate: &'static ModelEntry,
}

/// [`Picks`] as catalog ids, for the windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelPicks {
    pub best: String,
    pub fast: String,
    pub accurate: String,
}

impl From<Picks> for ModelPicks {
    fn from(picks: Picks) -> Self {
        Self {
            best: picks.best.id.clone(),
            fast: picks.fast.id.clone(),
            accurate: picks.accurate.id.clone(),
        }
    }
}

/// One model that speaks the ranked language.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RankedModel {
    pub id: String,
    /// Share of words wrong in the language; `None` where it wasn't measured.
    pub error_percent: Option<f64>,
}

/// The recommendation for one language, as the windows show it.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelRanking {
    /// The language ranked for: `auto` or an identity such as `de`.
    pub language: String,
    pub picks: ModelPicks,
    /// Every model that speaks it, best score first; unmeasured ones last.
    pub models: Vec<RankedModel>,
}

struct Candidate {
    model: &'static ModelEntry,
    error: f64,
    wait: f64,
    cpu_wait: f64,
    score: f64,
}

/// Lowest wins: ratios, so 3 s → 1 s weighs like 1.5 s → 0.5 s.
fn best_score(error: f64, wait: f64, streaming: bool) -> f64 {
    let accuracy = if streaming {
        error * (1.0 - method::STREAMING_ERROR_DISCOUNT)
    } else {
        error
    };
    let beta = (1.0 / (1.0 - method::SPEED_TRADE_ERROR_SHARE)).ln() / 3f64.ln();
    (accuracy + method::ERROR_OFFSET_PERCENT).ln()
        + beta * wait.max(method::INSTANT_WAIT_SECONDS).ln()
}

fn lowest(
    candidates: &[&Candidate],
    within: impl Fn(&Candidate) -> bool,
    key: impl Fn(&Candidate) -> f64,
) -> Option<&'static ModelEntry> {
    candidates
        .iter()
        .filter(|c| within(c))
        .min_by(|a, b| key(a).total_cmp(&key(b)))
        .map(|c| c.model)
}

/// Whether models run on a GPU: the machine has one and this build can use
/// it (dev builds leave the `gpu` feature off and run on the CPU).
pub fn on_gpu() -> bool {
    cfg!(feature = "gpu") && crate::platform::hardware::cached_profile().execution_provider != "cpu"
}

/// The models that speak the saved language (`None` is English), scored on
/// this kind of machine. Auto-detect is ranked on English among the
/// multilingual models.
struct Scored {
    /// `auto` or the language's identity.
    language: String,
    speaking: Vec<&'static ModelEntry>,
    /// The measured ones among `speaking`.
    measured: Vec<Candidate>,
}

/// Seconds to transcribe a 30 s dictation, on a GPU or the CPU.
pub fn wait_on(model: &ModelEntry, on_gpu: bool) -> f64 {
    let bench = &model.benchmark;
    method::DICTATION_SECONDS / if on_gpu { bench.gpu_xrt } else { bench.cpu_xrt }
}

fn score(saved_language: Option<&str>, on_gpu: bool) -> Scored {
    let auto = saved_language == Some(language::AUTO);
    let wanted = match saved_language {
        Some(code) if !auto => language::identity(code),
        _ => language::DEFAULT,
    };
    let speaking: Vec<&'static ModelEntry> = catalog::all()
        .iter()
        .filter(|m| !auto || m.multilingual)
        .filter(|m| {
            m.languages
                .iter()
                .any(|code| language::identity(code) == wanted)
        })
        .collect();
    let measured = speaking
        .iter()
        .filter_map(|&model| {
            // Keyed by the model's own code for the language.
            let error = *model
                .benchmark
                .errors
                .iter()
                .find(|(code, _)| language::identity(code) == wanted)?
                .1;
            let wait = wait_on(model, on_gpu);
            let streaming = model.pipelines.contains(&Pipeline::Streaming);
            Some(Candidate {
                model,
                error,
                wait,
                cpu_wait: wait_on(model, false),
                score: best_score(error, wait, streaming),
            })
        })
        .collect();
    Scored {
        language: if auto { language::AUTO } else { wanted }.to_owned(),
        speaking,
        measured,
    }
}

impl Scored {
    fn picks(&self) -> Picks {
        let usable: Vec<&Candidate> = self
            .measured
            .iter()
            .filter(|c| c.error < method::MAX_LANGUAGE_ERROR_PERCENT)
            .collect();
        if usable.is_empty() {
            // Nothing clears the floor: the closest one carries every role.
            let all: Vec<&Candidate> = self.measured.iter().collect();
            let closest = lowest(&all, |_| true, |c| c.error)
                // Unmeasured language: the most capable model that speaks it.
                .or_else(|| self.speaking.last().copied())
                .unwrap_or_else(|| catalog::all().first().expect("catalog is non-empty"));
            return Picks {
                best: closest,
                fast: closest,
                accurate: closest,
            };
        }

        let best = lowest(
            &usable,
            |c| c.wait <= method::OVERALL_MAX_WAIT_SECONDS,
            |c| c.score,
        )
        .or_else(|| {
            lowest(
                &usable,
                |c| c.wait <= method::ACCURATE_MAX_WAIT_SECONDS,
                |c| c.score,
            )
        })
        .or_else(|| lowest(&usable, |_| true, |c| c.wait + c.error / 1000.0))
        .expect("usable is non-empty");
        let fast = lowest(
            &usable,
            |c| c.cpu_wait <= method::FAST_CPU_MAX_WAIT_SECONDS,
            |c| c.error,
        )
        .or_else(|| lowest(&usable, |_| true, |c| c.cpu_wait + c.error / 1000.0))
        .expect("usable is non-empty");
        let accurate = lowest(
            &usable,
            |c| c.wait <= method::ACCURATE_MAX_WAIT_SECONDS,
            |c| c.error,
        )
        .or_else(|| lowest(&usable, |_| true, |c| c.error))
        .expect("usable is non-empty");

        Picks {
            best,
            fast,
            accurate,
        }
    }
}

/// Picks for the saved language (`None` is English) on this kind of machine.
pub fn recommend(saved_language: Option<&str>, on_gpu: bool) -> Picks {
    score(saved_language, on_gpu).picks()
}

/// [`recommend`] with every model that speaks the language, best first.
pub fn rank(saved_language: Option<&str>, on_gpu: bool) -> ModelRanking {
    let scored = score(saved_language, on_gpu);
    let mut measured: Vec<&Candidate> = scored.measured.iter().collect();
    measured.sort_by(|a, b| a.score.total_cmp(&b.score));
    let models = measured
        .iter()
        .map(|c| RankedModel {
            id: c.model.id.clone(),
            error_percent: Some(c.error),
        })
        .chain(
            scored
                .speaking
                .iter()
                .filter(|m| !scored.measured.iter().any(|c| c.model.id == m.id))
                .map(|m| RankedModel {
                    id: m.id.clone(),
                    error_percent: None,
                }),
        )
        .collect();
    ModelRanking {
        picks: scored.picks().into(),
        language: scored.language,
        models,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/models/provider.rs"]
mod tests;
