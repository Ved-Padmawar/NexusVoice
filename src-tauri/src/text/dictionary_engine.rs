use std::collections::HashSet;
use std::sync::OnceLock;

use rphonetic::DoubleMetaphone;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use crate::data::dictionary::DictionaryEntry;

use super::lexicon::{is_common, is_known};

// ---------------------------------------------------------------------------
// Stop words — too common to be a spelling worth knowing
// ---------------------------------------------------------------------------
fn stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "a", "i", "am", "an", "as", "at", "be", "by", "do", "go", "he", "if", "in", "is", "it",
            "me", "my", "no", "of", "on", "or", "so", "to", "up", "us", "we", "and", "are", "but",
            "can", "did", "for", "get", "got", "had", "has", "her", "him", "his", "how", "its",
            "let", "may", "not", "now", "off", "old", "one", "our", "out", "own", "put", "run",
            "say", "see", "she", "the", "too", "two", "use", "was", "way", "who", "why", "yet",
            "you", "your", "they", "them", "then", "than", "that", "this", "with", "have", "from",
            "been", "will", "were", "when", "what", "said", "just", "also", "into", "over", "more",
            "some", "time", "very", "here", "even", "know", "back", "only", "come", "like", "make",
            "most", "much", "need", "same", "such", "take", "well", "went", "which", "would",
            "could", "should", "there", "their", "about", "after", "where", "these", "those",
            "being", "doing", "going", "having", "making", "taking", "every", "other", "right",
            "might", "shall", "while", "still", "again", "never", "always", "often", "maybe",
            "thing", "think", "great", "small", "large", "first", "last", "next", "many", "each",
            "both", "few", "already", "before", "between",
        ]
        .into()
    })
}

pub fn is_stopword(word: &str) -> bool {
    stopwords().contains(word)
}

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionResult {
    pub term: String,
    pub replacement: String,
    pub exact: bool,
}

/// A dictionary entry with its [`match_key`], and how that sounds.
#[derive(Clone)]
struct Keyed {
    key: String,
    sound: Option<Sound>,
    entry: DictionaryEntry,
}

impl Keyed {
    fn result(&self, exact: bool) -> CorrectionResult {
        CorrectionResult {
            term: self.entry.term.clone(),
            replacement: self.entry.replacement.clone(),
            exact,
        }
    }
}

/// Longest run of words tried as one dictionary term.
pub const MAX_SPAN: usize = 3;

/// The key a term matches on: lowercased with spaces removed, so a term typed
/// as "Next JS" matches "next js" as spoken. Two terms with one key are the
/// same entry.
pub fn match_key(term: &str) -> String {
    term.split_whitespace().collect::<String>().to_lowercase()
}

/// How a lowercase word sounds. `None` outside the Latin alphabet, which the
/// encoder cannot read, and for words so short that many sound alike.
#[derive(Clone)]
struct Sound {
    /// The word without its accents.
    letters: String,
    code: String,
}

impl Sound {
    const MIN_LETTERS: usize = 5;

    fn of(lower: &str) -> Option<Self> {
        let letters: String = lower.nfd().filter(|c| !is_combining_mark(*c)).collect();
        if !letters.is_ascii() || letters.len() < Self::MIN_LETTERS {
            return None;
        }
        let code = DoubleMetaphone::default()
            .double_metaphone(&letters)
            .primary();
        (!code.is_empty()).then_some(Self { letters, code })
    }

    /// The letters in which `other` differs, if it could be this word misheard.
    /// It must both sound the same and be spelled close: "received" is spelled
    /// close to "recoiled", and "thought" sounds like "theta".
    fn misheard_as(&self, other: &Self) -> Option<usize> {
        if self.code != other.code || self.letters.as_bytes()[0] != other.letters.as_bytes()[0] {
            return None;
        }
        let differ = strsim::levenshtein(&self.letters, &other.letters);
        let longer = self.letters.len().max(other.letters.len());
        let allowed = if longer > Self::MIN_LETTERS { 2 } else { 1 };
        (differ <= allowed).then_some(differ)
    }
}

/// One whitespace-separated token: the whitespace before it, then any
/// punctuation around its word. `word` is empty for a token without letters,
/// whose text is then all `prefix`.
struct Token<'a> {
    gap: &'a str,
    prefix: &'a str,
    word: &'a str,
    suffix: &'a str,
}

fn tokenize(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let gap_len = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        let (gap, after) = rest.split_at(gap_len);
        let token_len = after.find(char::is_whitespace).unwrap_or(after.len());
        let (token, remainder) = after.split_at(token_len);
        rest = remainder;

        let start = token
            .find(|c: char| c.is_alphabetic())
            .unwrap_or(token.len());
        let end = token.rfind(|c: char| c.is_alphabetic()).map_or(0, |i| {
            i + token[i..].chars().next().map_or(0, char::len_utf8)
        });
        tokens.push(if start < end {
            Token {
                gap,
                prefix: &token[..start],
                word: &token[start..end],
                suffix: &token[end..],
            }
        } else {
            Token {
                gap,
                prefix: token,
                word: "",
                suffix: "",
            }
        });
    }
    tokens
}

/// In-memory dictionary correction engine.
/// Constructed from a snapshot of dictionary entries — no DB access at correction time.
#[derive(Clone)]
pub struct DictionaryCorrectionEngine {
    entries: Vec<Keyed>,
    /// Leave words alone that only resemble a term.
    exact_only: bool,
}

impl DictionaryCorrectionEngine {
    pub fn new(entries: Vec<DictionaryEntry>, exact_only: bool) -> Self {
        let entries = entries
            .into_iter()
            .map(|entry| {
                let key = match_key(&entry.term);
                Keyed {
                    sound: Sound::of(&key),
                    key,
                    entry,
                }
            })
            .collect();
        Self {
            entries,
            exact_only,
        }
    }

    /// Apply dictionary corrections to a full text string. Each position first
    /// tries a run of neighbouring words as one term ("next js" → "Next.js",
    /// where speech-to-text split a name), then the single word.
    /// Punctuation attached to words and the whitespace between them (newlines
    /// in formatted output) are preserved.
    /// Returns the corrected text and the list of matched terms (for hit tracking).
    pub fn apply_to_text(&self, text: &str) -> (String, Vec<String>) {
        if self.entries.is_empty() {
            return (text.to_string(), vec![]);
        }
        let tokens = tokenize(text);
        let mut result = String::with_capacity(text.len());
        let mut matched_terms: Vec<String> = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let token = &tokens[i];
            result.push_str(token.gap);
            result.push_str(token.prefix);
            let consumed = if let Some((consumed, correction)) = self
                .correct_span(&tokens[i..])
                .or_else(|| self.correct_word(token.word).map(|c| (1, c)))
            {
                result.push_str(&correction.replacement);
                matched_terms.push(correction.term);
                consumed
            } else {
                result.push_str(token.word);
                1
            };
            result.push_str(tokens[i + consumed - 1].suffix);
            i += consumed;
        }
        (result, matched_terms)
    }

    /// The longest run of up to [`MAX_SPAN`] words that exactly matches one
    /// term — a near miss would swallow a word ("docker hi"). Never joined
    /// across punctuation or a line break.
    fn correct_span(&self, tokens: &[Token]) -> Option<(usize, CorrectionResult)> {
        (2..=MAX_SPAN.min(tokens.len())).rev().find_map(|len| {
            let span = &tokens[..len];
            let joinable = span.iter().all(|t| !t.word.is_empty())
                && span[..len - 1].iter().all(|t| t.suffix.is_empty())
                && span[1..]
                    .iter()
                    .all(|t| t.prefix.is_empty() && !t.gap.contains('\n'));
            if !joinable {
                return None;
            }
            let joined: String = span.iter().map(|t| t.word).collect();
            // "Me as" is not "meas", unless the term is written in words too.
            let everyday = span.iter().all(|t| is_common(t.word))
                && span.iter().any(|t| is_stopword(&t.word.to_lowercase()));
            self.exact(&joined.to_lowercase())
                .filter(|c| !everyday || c.term.contains(' '))
                .map(|c| (len, c))
        })
    }

    /// [`Self::correct`] that keeps a word's ending: "Docker's", "Dockers".
    fn correct_word(&self, word: &str) -> Option<CorrectionResult> {
        let whole = self.correct(word);
        if whole.as_ref().is_some_and(|c| c.exact) {
            return whole;
        }
        let reattach = |ending: &str, mut c: CorrectionResult| {
            // The replacement may be a possessive itself: "Levi's".
            if !c.replacement.ends_with(ending) {
                c.replacement.push_str(ending);
            }
            c
        };
        for ending in ["'s", "’s"] {
            if let Some(stem) = word.strip_suffix(ending) {
                return whole.or_else(|| self.correct(stem).map(|c| reattach(ending, c)));
            }
        }
        // Plural only of an exact term spelled as its replacement; "postgress"
        // is a misspelling.
        word.strip_suffix('s')
            .filter(|stem| !stem.ends_with('s'))
            .and_then(|stem| self.exact(&stem.to_lowercase()))
            .filter(|c| c.replacement.eq_ignore_ascii_case(&c.term))
            .map(|c| reattach("s", c))
            .or(whole)
    }

    /// Case-insensitive exact match; `lower` must already be lowercase.
    fn exact(&self, lower: &str) -> Option<CorrectionResult> {
        self.entries
            .iter()
            .find(|k| k.key == lower)
            .map(|k| k.result(true))
    }

    pub fn correct(&self, input: &str) -> Option<CorrectionResult> {
        // Skip tokens with digits ("v2", "mp3", "gpt4") and all-uppercase ones
        // of 2+ chars, which are already acronyms.
        if input.chars().any(|c| c.is_ascii_digit())
            || (input.len() >= 2 && input.chars().all(char::is_uppercase))
        {
            return None;
        }
        let lower = input.to_lowercase();
        if let Some(exact) = self.exact(&lower) {
            return Some(exact);
        }
        // "Camera" is never a misheard "Camro".
        if self.exact_only || is_known(&lower) {
            return None;
        }
        self.misheard(&lower)
    }

    /// The one entry `lower` could be a mishearing of, if it is a clear winner.
    fn misheard(&self, lower: &str) -> Option<CorrectionResult> {
        let heard = Sound::of(lower)?;
        let mut close: Vec<(usize, &Keyed)> = self
            .entries
            .iter()
            .filter_map(|keyed| Some((keyed.sound.as_ref()?.misheard_as(&heard)?, keyed)))
            .collect();
        close.sort_by_key(|(differ, _)| *differ);
        match close.as_slice() {
            [(_, only)] => Some(only.result(false)),
            [(best, keyed), (second, _), ..] if best + 1 < *second => Some(keyed.result(false)),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
#[cfg(test)]
#[path = "../../tests/unit/text/dictionary_engine.rs"]
mod tests;
