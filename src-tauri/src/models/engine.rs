//! Transcription engine: a loaded model, running in its own worker process.

use std::path::Path;

use serde::{Deserialize, Serialize};
use transcribe_cpp::{RunExtension, RunOptions, StreamOptions, TimestampKind, WhisperRunOptions};

use crate::engine::{CancelMark, Canceller, EngineError, OnState, Ran, Supervisor, WorkerSpec};
use crate::models::catalog::ModelEntry;
use crate::models::decode::StreamSession;
use crate::models::transcript::{TimedSegment, Word};

/// Sung/noise content; the whole segment is dropped.
const MUSIC_NOTE: char = '♪';

/// Above this probability a window is treated as non-speech.
const NO_SPEECH_THOLD: f32 = 0.6;
/// Repetition guard against hallucination loops.
const COMPRESSION_RATIO_THOLD: f32 = 2.4;
/// Fallback ladder: a decode failing the thresholds retries at t = 0.2, 0.4, …
const TEMPERATURE: f32 = 0.0;
const TEMPERATURE_INC: f32 = 0.2;
/// Disables the ladder for provisional passes.
const TEMPERATURE_INC_OFF: f32 = 0.0;
const LOGPROB_THOLD: f32 = -1.0;
/// Two seconds: long enough for a stream to decode, not just buffer.
const WARMUP_SAMPLES: usize = 32_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// Local agreement, while recording.
    Provisional,
    Final,
}

/// What is known of the speech before it is decoded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hints {
    /// The saved language: a code, `auto`, or `None` for the default.
    pub language: Option<String>,
    /// Spellings from the dictionary, most used first.
    #[serde(default)]
    pub vocabulary: Vec<String>,
}

/// One decode's result.
pub struct Decoded {
    pub segments: Vec<TimedSegment>,
    /// The decode stopped early, so the end may be missing.
    pub truncated: bool,
}

/// Calls from several threads take turns on the worker; only
/// [`Self::cancel`] cuts in.
pub struct TranscriptionEngine {
    supervisor: Supervisor,
    /// Finest granularity this model accepts, resolved once at load.
    timestamps: TimestampKind,
    /// Whether the model drives its own streaming session, read once at load.
    supports_streaming: bool,
    /// Whether a decode, though never a stream, listens for the vocabulary.
    supports_vocabulary: bool,
    /// Codes the model accepts; empty means it advertises none.
    languages: Vec<String>,
    pub entry: &'static ModelEntry,
}

/// The user-facing message for a model that would not load; the engine's own
/// wording stays in the log.
fn load_failure(entry: &ModelEntry, cause: &dyn std::fmt::Display) -> String {
    log::error!("failed to load {}: {cause}", entry.display_name);
    format!(
        "Couldn't load {}. The file may be damaged - try downloading it again.",
        entry.display_name
    )
}

impl TranscriptionEngine {
    /// Load `entry` from `models_dir`, in a worker that finds the CUDA pack in
    /// `app_data_dir`. A cancel through `canceller` after `mark` stops the load.
    pub fn new(
        models_dir: &Path,
        app_data_dir: &Path,
        entry: &'static ModelEntry,
        canceller: Canceller,
        mark: CancelMark,
        on_state: OnState,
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
            on_state,
        )
        .map_err(|e| load_failure(entry, &e))?;

        // The bound device may differ from the request (e.g. CPU fallback).
        log::info!(
            "loaded {} (arch {}, device {})",
            entry.display_name,
            info.arch,
            info.device
        );

        // Asking for finer than the model offers is rejected outright.
        let caps = info.capabilities;
        let timestamps = match caps.max_timestamp_kind {
            TimestampKind::None => TimestampKind::None,
            TimestampKind::Segment => TimestampKind::Segment,
            _ => TimestampKind::Word,
        };
        log::info!("timestamp granularity: {timestamps:?}");

        let engine = Self {
            supervisor,
            timestamps,
            supports_streaming: caps.supports_streaming,
            supports_vocabulary: info.supports_vocabulary,
            languages: caps.languages,
            entry,
        };

        // A GPU compiles its shaders on first use, so warm up the path this
        // model's dictations take: a stream runs others than a batch decode.
        let silence = vec![0.0f32; WARMUP_SAMPLES];
        if engine.supports_streaming {
            if let Ok(mut stream) = engine.stream(mark, &Hints::default()) {
                stream.feed(&silence);
                stream.finalize();
            }
        } else {
            let hints = Hints::default();
            let _ = engine.transcribe_segments(mark, &silence, "", Pass::Final, &hints);
        }
        log::info!("engine warmed up");

        Ok(engine)
    }

    /// The transcript's known language: the decode hint, else the model's only
    /// one. `None` when it auto-detects among several.
    pub fn output_language(&self, hints: &Hints) -> Option<String> {
        self.pinned_language(hints)
            .or_else(|| match self.languages.as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            })
    }

    /// The language a decode is pinned to; `None` auto-detects. English-only
    /// models know nothing else, whatever the setting says.
    fn pinned_language(&self, hints: &Hints) -> Option<String> {
        let wanted = if self.entry.multilingual {
            crate::models::language::resolve(hints.language.as_deref())
        } else {
            Some("en")
        };
        resolve_language(&self.languages, wanted)
    }

    /// Backend the model runs on now: "cuda", "vulkan" or "cpu".
    pub fn backend(&self) -> String {
        self.supervisor.backend()
    }

    /// Whether the loaded model can drive its own streaming session. Alone
    /// picks the decode path.
    pub fn supports_streaming(&self) -> bool {
        self.supports_streaming
    }

    /// See [`Self::transcribe_segments`]; streams know no vocabulary.
    pub fn supports_vocabulary(&self) -> bool {
        self.supports_vocabulary
    }

    /// Begin the model's own streaming session. Other decodes wait until it
    /// ends.
    pub fn stream(&self, mark: CancelMark, hints: &Hints) -> Result<StreamSession<'_>, String> {
        // No prompt: streaming models carry their own context across feeds.
        let options = RunOptions {
            vocabulary: Vec::new(),
            ..self.run_options("", Pass::Final, hints)
        };
        // Default options keep each family's tuned commit strategy.
        self.supervisor
            .stream(mark, &options, &StreamOptions::default())
            .map(StreamSession::new)
            .map_err(|e| format!("failed to begin stream: {e}"))
    }

    /// Work given this mark is stopped by any later [`Self::cancel`].
    pub fn cancel_mark(&self) -> CancelMark {
        self.supervisor.cancel_mark()
    }

    /// A mark for a decode while recording, which [`Self::interrupt`] may stop too.
    pub fn provisional_mark(&self) -> CancelMark {
        self.supervisor.provisional_mark()
    }

    /// Stop the provisional decode in progress and any marked before now,
    /// keeping the model loaded.
    pub fn interrupt(&self) {
        self.supervisor.interrupt();
    }

    /// Stop the decode in progress and any marked before now. The next
    /// decode reloads the model in a fresh worker.
    pub fn cancel(&self) {
        self.supervisor.cancel();
    }

    fn run_options(&self, prompt: &str, pass: Pass, hints: &Hints) -> RunOptions {
        // A non-whisper arch rejects this extension with INVALID_ARG.
        let family = self.entry.is_whisper().then(|| {
            let prompt = whisper_prompt(&hints.vocabulary, prompt);
            RunExtension::Whisper(WhisperRunOptions {
                initial_prompt: (!prompt.is_empty()).then_some(prompt),
                temperature: Some(TEMPERATURE),
                temperature_inc: Some(match pass {
                    Pass::Provisional => TEMPERATURE_INC_OFF,
                    Pass::Final => TEMPERATURE_INC,
                }),
                compression_ratio_thold: Some(COMPRESSION_RATIO_THOLD),
                logprob_thold: Some(LOGPROB_THOLD),
                no_speech_thold: Some(NO_SPEECH_THOLD),
                ..Default::default()
            })
        });

        RunOptions {
            // Decides how finely the pipeline can trim.
            timestamps: self.timestamps,
            language: self.pinned_language(hints),
            // Whisper has it in its prompt and rejects both.
            vocabulary: if self.supports_vocabulary && family.is_none() {
                hints.vocabulary.clone()
            } else {
                Vec::new()
            },
            family,
            ..Default::default()
        }
    }

    /// Transcribe 16 kHz mono f32 samples. `prompt` is the text before them.
    pub fn transcribe_segments(
        &self,
        mark: CancelMark,
        samples_16k: &[f32],
        prompt: &str,
        pass: Pass,
        hints: &Hints,
    ) -> Result<Decoded, String> {
        // Decoders require at least a second of audio at 16 kHz.
        const MIN_SAMPLES: usize = 16_000;
        let padded;
        let samples = if samples_16k.len() < MIN_SAMPLES {
            padded = {
                let mut v = samples_16k.to_vec();
                v.resize(MIN_SAMPLES, 0.0);
                v
            };
            padded.as_slice()
        } else {
            samples_16k
        };

        let options = self.run_options(prompt, pass, hints);
        match self.supervisor.transcribe(mark, samples, &options) {
            Ok(Ran {
                transcript,
                truncated,
            }) => Ok(Decoded {
                segments: build_segments(&transcript),
                truncated,
            }),
            Err(EngineError::Cancelled) => Err("Transcription was cancelled.".to_string()),
            Err(e) => {
                log::error!("transcribe failed: {e}");
                Err("Transcription failed. Please try again.".to_string())
            }
        }
    }
}

/// The vocabulary, then the text before the audio. Whisper drops the start of a
/// prompt that is too long, so the most used spellings come last.
fn whisper_prompt(vocabulary: &[String], context: &str) -> String {
    if vocabulary.is_empty() {
        return context.to_string();
    }
    let terms: Vec<&str> = vocabulary.iter().rev().map(String::as_str).collect();
    format!("{}. {context}", terms.join(", "))
        .trim_end()
        .to_string()
}

/// Keep `language` only if the model advertises it — an unadvertised code is
/// rejected outright, failing every decode. A bare code matches the model's
/// locale for it (`en` → `en-GB`), since models advertise BCP-47; an
/// unsupported one falls back to the model's English, else auto-detect.
fn resolve_language(advertised: &[String], language: Option<&str>) -> Option<String> {
    use crate::models::language::{identity, primary_of, DEFAULT};

    let code = language?;
    if advertised.is_empty() || advertised.iter().any(|l| l == code) {
        return Some(code.to_string());
    }
    if let Some(locale) = advertised.iter().find(|l| identity(l) == identity(code)) {
        return Some(locale.clone());
    }
    advertised
        .iter()
        .find(|l| primary_of(l) == DEFAULT)
        .cloned()
}

/// Fold a transcript's word rows into the per-segment shape the pipeline wants.
fn build_segments(transcript: &transcribe_cpp::Transcript) -> Vec<TimedSegment> {
    // A model without timestamps reports every segment as ending at 0 ms.
    let timed = transcript.timestamp_kind != TimestampKind::None;
    let mut segments: Vec<TimedSegment> = Vec::with_capacity(transcript.segments.len());

    for (idx, seg) in transcript.segments.iter().enumerate() {
        if seg.text.contains(MUSIC_NOTE) {
            continue;
        }

        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let seg_index = idx as i32;
        let mut words: Vec<Word> = transcript
            .words
            .iter()
            .filter(|w| w.seg_index == seg_index)
            .map(|w| Word {
                text: strip_hallucination_tokens(&w.text).trim().to_string(),
                // Milliseconds here; the pipeline works in centiseconds.
                start_cs: (w.t0_ms >= 0).then_some(w.t0_ms / 10),
            })
            .collect();

        // A model that emitted no word rows still yields usable text.
        if words.is_empty() {
            words = split_segment_text(&seg.text);
        }

        words.retain(|w| !w.text.is_empty());
        if words.is_empty() {
            continue;
        }

        segments.push(TimedSegment {
            words,
            end_ms: timed.then_some(seg.t1_ms),
        });
    }

    segments
}

/// Split a segment on whitespace when the model emitted no word rows. The words
/// carry no end time: trimming at the segment's end would drop later words.
fn split_segment_text(text: &str) -> Vec<Word> {
    strip_hallucination_tokens(text)
        .split_whitespace()
        .map(|w| Word {
            text: w.to_string(),
            start_cs: None,
        })
        .collect()
}

/// Remove silence/noise hallucination tokens wherever they appear (case-insensitive).
/// Collapses the doubled space left behind.
fn strip_hallucination_tokens(segment: &str) -> String {
    const TOKENS: [&str; 5] = [
        "[blank_audio]",
        "[silence]",
        "[noise]",
        "[music]",
        "(music)",
    ];

    let mut out = segment.to_string();
    for token in TOKENS {
        loop {
            let lower = out.to_ascii_lowercase();
            let Some(pos) = lower.find(token) else { break };
            out.replace_range(pos..pos + token.len(), "");
        }
    }
    // Token removal can leave "word  word" — collapse runs of spaces.
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out
}

#[cfg(test)]
#[path = "../../tests/unit/models/engine.rs"]
mod tests;
