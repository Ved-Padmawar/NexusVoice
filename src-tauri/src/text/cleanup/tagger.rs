//! The cleanup model: Hex's third cleanup tagger (github.com/anomalyco/hex,
//! MIT, see `LICENSE`), of which this is a port. It only marks words, so it
//! can drop them or change their punctuation and case, never write new ones.
//!
//! Its rewriting of spoken numbers and symbols is left out: it also turned
//! "git commit dash m" into "commit-m".

use std::io::{Cursor, Read};

use serde::Deserialize;

use super::crf::Crf;
use super::network::{Network, Scores};
use super::render::{render, Floors, Punctuation};
use super::safety::{enforce, Action, Protected};
use super::tokenizer::Tokenizer;
use super::words;

const FOLDER: &str = "cleanup-v3";
/// The longest run of the model, in tokens, and the words two runs share so
/// that each word is read with some context on both sides.
const WINDOW: usize = 256;
const OVERLAP: usize = 16;

/// Which transcripts these are like, of those the model was trained on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Parakeet,
    /// Well punctuated, as most models write.
    Punctuated,
}

#[derive(Deserialize)]
struct Config {
    #[serde(rename = "action_crf")]
    actions: Crf,
    #[serde(rename = "punct_pair")]
    punctuation: Punctuation,
    #[serde(rename = "decode_by_asr")]
    settings: Settings,
}

#[derive(Deserialize)]
struct Settings {
    parakeet: Thresholds,
    #[serde(rename = "qwen3")]
    punctuated: Thresholds,
}

#[derive(Deserialize)]
struct Thresholds {
    keep_bias: f64,
    #[serde(rename = "min_span_prob")]
    deletion: f64,
    #[serde(flatten)]
    floors: Floors,
}

pub struct Tagger {
    tokenizer: Tokenizer,
    network: Network,
    config: Config,
}

impl Tagger {
    /// Load it from the zip `archive` it comes in.
    pub fn load(archive: &[u8]) -> Result<Self, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| e.to_string())?;
        let mut read = |name: &str| {
            let mut bytes = Vec::new();
            archive
                .by_name(&format!("{FOLDER}/{name}"))
                .map_err(|e| e.to_string())?
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(bytes)
        };
        let tagger = Self {
            config: serde_json::from_slice(&read("runtime.json")?).map_err(|e| e.to_string())?,
            tokenizer: Tokenizer::parse(&read("tokenizer.json")?)?,
            network: Network::parse(&read("cleanup_tagger_v3.int8.onnx")?)
                .map_err(|e| format!("{e:#}"))?,
        };
        // The first run is the slow one.
        tagger.clean("Um, so we, we start.", Style::Punctuated, &[])?;
        Ok(tagger)
    }

    /// `text` without its fillers, false starts and corrected words. Words of
    /// the `vocabulary` are not taken for fillers.
    pub fn clean(&self, text: &str, style: Style, vocabulary: &[String]) -> Result<String, String> {
        let protected = Protected::new(vocabulary);
        let lines = text
            .split('\n')
            .map(|line| self.clean_line(line.trim(), style, &protected));
        Ok(lines.collect::<Result<Vec<_>, _>>()?.join("\n"))
    }

    fn clean_line(
        &self,
        line: &str,
        style: Style,
        protected: &Protected,
    ) -> Result<String, String> {
        let words = words::split(line);
        if words.is_empty() {
            return Ok(String::new());
        }
        let scores = self.score(&words, style)?;
        let thresholds = match style {
            Style::Parakeet => &self.config.settings.parakeet,
            Style::Punctuated => &self.config.settings.punctuated,
        };
        let per_word: Vec<_> = scores.iter().map(|word| word.action).collect();
        let mut actions: Vec<Action> = self
            .config
            .actions
            .constrained(thresholds.keep_bias)
            .decode(&per_word, thresholds.deletion)
            .into_iter()
            .map(Action::of)
            .collect();
        let texts: Vec<&str> = words.iter().map(|word| word.text).collect();
        enforce(&texts, &mut actions, protected);
        Ok(render(
            &words,
            &scores,
            &actions,
            &self.config.punctuation,
            &thresholds.floors,
            style == Style::Punctuated,
        ))
    }

    /// The model's view of each word, from the run it is furthest inside of.
    fn score(&self, words: &[words::Word], style: Style) -> Result<Vec<Scores>, String> {
        let family = match style {
            Style::Parakeet => "<asr:parakeet>",
            Style::Punctuated => "<asr:qwen3>",
        };
        let read: Vec<String> = words
            .iter()
            .map(|word| format!("{}{}", word.text, word.gap.trim_end()))
            .collect();
        let windows = self
            .tokenizer
            .windows(&read, &[family, "<style:prose>"], WINDOW, OVERLAP)?;
        let mut best: Vec<Option<(usize, Scores)>> = vec![None; words.len()];
        for window in windows {
            let tokens = self
                .network
                .run(&window.ids)
                .map_err(|e| format!("{e:#}"))?;
            let last = window.words.len() - 1;
            for (n, word) in window.words.enumerate() {
                let depth = n.min(last - n);
                if best[word]
                    .as_ref()
                    .is_none_or(|(deepest, _)| depth > *deepest)
                {
                    best[word] = Some((depth, tokens[window.starts[n]].clone()));
                }
            }
        }
        best.into_iter()
            .map(|scores| scores.map(|(_, scores)| scores))
            .collect::<Option<_>>()
            .ok_or_else(|| "a word was not read".to_string())
    }
}
