//! The model's tokenizer: byte-level BPE, as Hugging Face runs the
//! `tokenizer.json` beside the model. It was trained on words encoded one at a
//! time, so the only space there is comes before a dash.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

/// GPT-2's pre-tokenizer pattern.
static PIECES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s")
        .expect("a fixed pattern compiles")
});

#[derive(Deserialize)]
struct File {
    added_tokens: Vec<Added>,
    model: Model,
}

#[derive(Deserialize)]
struct Added {
    id: i64,
    content: String,
}

#[derive(Deserialize)]
struct Model {
    vocab: HashMap<String, i64>,
    merges: Vec<(String, String)>,
}

pub struct Tokenizer {
    /// Each pair of ids that merges: its rank, and the id it becomes.
    merges: HashMap<(i64, i64), (usize, i64)>,
    /// The id of each byte. Bytes that UTF-8 never holds have none.
    bytes: [Option<i64>; 256],
    /// The tokens around the words, by name.
    special: HashMap<String, i64>,
}

/// One run of the model: some of the line's words, as ids.
pub struct Window {
    pub words: Range<usize>,
    pub ids: Vec<i64>,
    /// Where in `ids` each of the words starts.
    pub starts: Vec<usize>,
}

/// GPT-2's printable stand-in for each byte.
fn byte_chars() -> impl Iterator<Item = char> {
    let mut stand_ins = (256..).filter_map(char::from_u32);
    (0..=255_u8).map(move |byte| match byte {
        b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF => char::from(byte),
        _ => stand_ins.next().expect("there are plenty of characters"),
    })
}

impl Tokenizer {
    pub fn parse(json: &[u8]) -> Result<Self, String> {
        let File {
            added_tokens,
            model: Model { vocab, merges },
        } = serde_json::from_slice(json).map_err(|e| format!("unreadable tokenizer: {e}"))?;
        let mut bytes = [None; 256];
        for (id, stand_in) in bytes.iter_mut().zip(byte_chars()) {
            *id = vocab.get(&stand_in.to_string()).copied();
        }
        let merges = merges
            .into_iter()
            .enumerate()
            .filter_map(|(rank, (left, right))| {
                let merged = vocab.get(&format!("{left}{right}"))?;
                Some(((*vocab.get(&left)?, *vocab.get(&right)?), (rank, *merged)))
            })
            .collect();
        Ok(Self {
            merges,
            bytes,
            special: added_tokens
                .into_iter()
                .map(|t| (t.content, t.id))
                .collect(),
        })
    }

    fn special(&self, name: &str) -> Result<i64, String> {
        self.special
            .get(name)
            .copied()
            .ok_or_else(|| format!("the tokenizer has no {name}"))
    }

    fn encode(&self, word: &str) -> Vec<i64> {
        let word: String = word.nfc().collect();
        PIECES
            .find_iter(&word)
            .flat_map(|piece| self.merge(piece.as_str()))
            .collect()
    }

    /// The lowest rank merges first, and of equal ranks the leftmost.
    fn merge(&self, piece: &str) -> Vec<i64> {
        let mut ids: Vec<i64> = piece
            .bytes()
            .filter_map(|byte| self.bytes[usize::from(byte)])
            .collect();
        while let Some((_, at, merged)) = ids
            .windows(2)
            .enumerate()
            .filter_map(|(at, pair)| {
                let &(rank, merged) = self.merges.get(&(pair[0], pair[1]))?;
                Some((rank, at, merged))
            })
            .min()
        {
            ids[at] = merged;
            ids.remove(at + 1);
        }
        ids
    }

    /// `words` in windows of at most `max` ids, each led by the `prefix` tokens
    /// and restating the last `overlap` words of the one before.
    pub fn windows(
        &self,
        words: &[String],
        prefix: &[&str],
        max: usize,
        overlap: usize,
    ) -> Result<Vec<Window>, String> {
        let mut lead = vec![self.special("[CLS]")?];
        for name in prefix {
            lead.push(self.special(name)?);
        }
        let end = self.special("[SEP]")?;
        let room = max - lead.len() - 1;
        let encoded: Vec<Vec<i64>> = words
            .iter()
            .map(|word| {
                let mut ids = self.encode(word);
                ids.truncate(room);
                ids
            })
            .collect();

        let mut windows = Vec::new();
        let mut first = 0;
        loop {
            let mut ids = lead.clone();
            let mut starts = Vec::new();
            for word in &encoded[first..] {
                if ids.len() + word.len() >= max {
                    break;
                }
                starts.push(ids.len());
                ids.extend(word);
            }
            ids.push(end);
            let next = first + starts.len();
            windows.push(Window {
                words: first..next,
                ids,
                starts,
            });
            if next >= words.len() {
                return Ok(windows);
            }
            first = next.saturating_sub(overlap).max(first + 1);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/text/cleanup/tokenizer.rs"]
mod tests;
