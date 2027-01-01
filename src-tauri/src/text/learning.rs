//! What a user's edits to a pasted transcript teach the dictionary.
//!
//! Most edits are second thoughts, and a wrong lesson spoils every later
//! dictation, so a doubtful edit teaches nothing. A lesson is a name or term
//! the model is unlikely to know, in place of words that sound like it.

use std::ops::Range;

use rphonetic::{DoubleMetaphone, Encoder};

use super::dictionary_engine::{is_stopword, MAX_SPAN};
use super::lexicon::{is_common, is_known};

/// The longest changed stretch compared word by word. A longer one is a rewrite.
const MAX_CHANGED: usize = 200;
/// Fewer letters than this sound like too many other words.
const MIN_LETTERS: usize = 4;
/// Long enough that no word's sound is cut short.
const SOUND_LENGTH: usize = 32;

/// Words the user replaced, and the transcript's words on either side.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edit {
    pub was: String,
    pub now: String,
    pub previous: Option<String>,
    pub next: Option<String>,
}

impl Edit {
    /// The edit with the word after it, then with the one before: "cloud code"
    /// to "Claude code".
    pub fn phrases(&self) -> impl Iterator<Item = (String, String)> + '_ {
        let Self { was, now, .. } = self;
        let after = self.next.iter();
        let before = self.previous.iter();
        after
            .map(move |next| (format!("{was} {next}"), format!("{now} {next}")))
            .chain(before.map(move |last| (format!("{last} {was}"), format!("{last} {now}"))))
    }
}

/// An entry for the dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub term: String,
    pub replacement: String,
}

/// The words of `text` without the punctuation around them. Editors curl the
/// apostrophes of a transcript, so they are made plain.
pub fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(|word| word.replace('\u{2019}', "'"))
        .collect()
}

/// What the user replaced within `pasted`, the transcript's place in the field
/// as it was `before`. `None` when the transcript is gone or rewritten, or is
/// not English, whose words are the only ones known here.
pub fn edits(before: &[String], pasted: &Range<usize>, after: &[String]) -> Option<Vec<Edit>> {
    let transcript = &before[pasted.clone()];
    let changes = changes(before, after)?;
    let inside = |was: &Range<usize>| was.start.max(pasted.start)..was.end.min(pasted.end);
    let gone = |(was, now): &(Range<usize>, Range<usize>)| {
        inside(was) == *pasted && (now.is_empty() || was != pasted)
    };
    if changes.iter().any(gone) {
        return None;
    }
    if transcript.len() > MAX_SPAN {
        let replaced: usize = changes.iter().map(|(was, _)| inside(was).len()).sum();
        let english = transcript.iter().filter(|word| is_known(word)).count();
        if replaced * 2 > transcript.len() || english * 2 < transcript.len() {
            return None;
        }
    }
    let edits = changes
        .into_iter()
        .filter(|(was, now)| {
            !was.is_empty() && !now.is_empty() && pasted.start <= was.start && was.end <= pasted.end
        })
        .map(|(was, now)| {
            let (heard, meant) = closest(&before[was.clone()], &after[now]);
            let heard = was.start + heard.start..was.start + heard.end;
            Edit {
                previous: before[pasted.start..heard.start].last().cloned(),
                next: before[heard.end..pasted.end].first().cloned(),
                was: before[heard].join(" "),
                now: meant.join(" "),
            }
        })
        .collect();
    Some(edits)
}

/// The part of a change that looks most like a correction: the user may have
/// gone on writing right after it, "cloud" to "Claude and then we".
fn closest<'a>(was: &[String], now: &'a [String]) -> (Range<usize>, &'a [String]) {
    let size = |words: &[String]| letters(&words.concat()).len();
    let all = size(was) + size(now);
    let (heard, meant) = ends(was.len())
        .flat_map(|heard| ends(now.len()).map(move |meant| (heard.clone(), meant)))
        .min_by_key(|(heard, meant)| {
            let (heard, meant) = (&was[heard.clone()], &now[meant.clone()]);
            let differ = strsim::levenshtein(&letters(&heard.concat()), &letters(&meant.concat()));
            // A letter left out costs half of one that does not fit.
            2 * differ + all - size(heard) - size(meant)
        })
        .unwrap_or((0..was.len(), 0..now.len()));
    (heard, &now[meant])
}

/// The runs of at most [`MAX_SPAN`] words at either end of `len` words, the
/// longest first.
fn ends(len: usize) -> impl Iterator<Item = Range<usize>> {
    (1..=len.min(MAX_SPAN))
        .rev()
        .flat_map(move |span| [0..span, len - span..len])
}

/// The runs of words that differ: where each was, and where it is now.
fn changes(before: &[String], after: &[String]) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let same = |(a, b): &(&String, &String)| a == b;
    let head = before.iter().zip(after).take_while(same).count();
    let tail = before[head..]
        .iter()
        .rev()
        .zip(after[head..].iter().rev())
        .take_while(same)
        .count();
    let was = &before[head..before.len() - tail];
    let now = &after[head..after.len() - tail];
    if was.len() > MAX_CHANGED || now.len() > MAX_CHANGED {
        return None;
    }

    // The most words kept from each pair of positions on.
    let mut kept = vec![vec![0_usize; now.len() + 1]; was.len() + 1];
    for i in (0..was.len()).rev() {
        for j in (0..now.len()).rev() {
            kept[i][j] = if was[i] == now[j] {
                kept[i + 1][j + 1] + 1
            } else {
                kept[i + 1][j].max(kept[i][j + 1])
            };
        }
    }

    let mut changes = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < was.len() || j < now.len() {
        let (from, to) = (i, j);
        while (i < was.len() || j < now.len()) && was.get(i) != now.get(j) {
            if j == now.len() || (i < was.len() && kept[i + 1][j] >= kept[i][j + 1]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        if (from, to) == (i, j) {
            i += 1;
            j += 1;
        } else {
            changes.push((head + from..head + i, head + to..head + j));
        }
    }
    Some(changes)
}

/// What `edit` teaches, if it corrects a misheard name.
pub fn lesson(edit: &Edit) -> Option<Lesson> {
    let was: Vec<&str> = edit.was.split(' ').collect();
    let now: Vec<&str> = edit.now.split(' ').collect();
    let wordlike = |word: &&str| {
        word.chars().any(char::is_alphabetic)
            && !word.contains(['/', '\\', ',', ':', '@', '(', ')'])
    };
    if was.len() > MAX_SPAN
        || now.len() > MAX_SPAN
        || !was.iter().chain(&now).all(wordlike)
        || edit.was.contains(|c: char| c.is_ascii_digit())
        || now
            .iter()
            .any(|word| is_stopword(&word.to_lowercase()) || word.chars().count() == 1)
        || !now.iter().any(|word| is_worth_learning(word))
    {
        return None;
    }

    let (heard, meant) = (letters(&edit.was), letters(&edit.now));
    let replace = |term: &str| {
        Some(Lesson {
            term: term.to_string(),
            replacement: edit.now.clone(),
        })
    };
    // A term matches without its spaces: "securi ty" would catch "security".
    let split = if heard == meant { &now } else { &was };
    if split.len() > 1 && is_known(&heard) {
        return None;
    }
    let has_stopword = was.iter().any(|word| is_stopword(&word.to_lowercase()));
    if heard == meant {
        // Lowercasing or splitting a word is taste, and every model knows to
        // write "December"; a capital or a join is a lesson on a name only.
        // "START" is a shout.
        let shouted = is_common(&edit.was) && !edit.now.contains(char::is_lowercase);
        let named = now.iter().any(|word| is_branded(word) || !is_known(word));
        let joined = now.len() < was.len() && capitals(&edit.now) > 0 && !has_stopword;
        let styled = capitals(&edit.now) > capitals(&edit.was) || joined;
        return if named && styled && !shouted {
            replace(&edit.was)
        } else {
            None
        };
    }
    if heard.len() < MIN_LETTERS || is_inflection(&heard, &meant) || !sounds_like(&heard, &meant) {
        return None;
    }
    let everyday = was.iter().all(|word| is_known(word)) || has_stopword;
    if !everyday {
        return replace(&edit.was);
    }
    // "Cloud" must stay "cloud" in other sentences, so only the phrase it was
    // heard in is replaced: "cloud code".
    let a_sure_name = capitals(&edit.now) > 0 && sound(&heard) == sound(&meant);
    if !a_sure_name || has_stopword {
        return None;
    }
    let itself = (was.len() > 1).then(|| (edit.was.clone(), edit.now.clone()));
    itself
        .into_iter()
        .chain(edit.phrases())
        .find(|(term, _)| is_telling(term))
        .map(|(term, replacement)| Lesson { term, replacement })
}

/// Whether a phrase of everyday words says enough to be replaced wherever it
/// is heard: "cloud code", but not "the cloud".
fn is_telling(phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split(' ').collect();
    words.len() <= MAX_SPAN
        && !is_known(&letters(phrase))
        && words
            .iter()
            .all(|word| letters(word).len() >= MIN_LETTERS && !is_stopword(&word.to_lowercase()))
}

/// A word a model may not know how to spell: "Kubernetes", "GitHub", "Claude".
fn is_worth_learning(word: &str) -> bool {
    let proper = word.starts_with(char::is_uppercase) && !is_common(word);
    proper || is_branded(word) || !is_known(word)
}

/// Spelled its own way: "GitHub", "iPhone", "NASA".
fn is_branded(word: &str) -> bool {
    word.chars().skip(1).any(char::is_uppercase)
}

fn capitals(text: &str) -> usize {
    text.chars().filter(|c| c.is_uppercase()).count()
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether the two differ only by a grammatical ending: "Korea", "Korean".
fn is_inflection(a: &str, b: &str) -> bool {
    const ENDINGS: [&str; 14] = [
        "s", "es", "d", "ed", "ing", "n", "an", "ian", "ese", "i", "ish", "ly", "er", "y",
    ];
    a.strip_prefix(b)
        .or_else(|| b.strip_prefix(a))
        .is_some_and(|ending| ENDINGS.contains(&ending))
}

fn sound(letters: &str) -> String {
    DoubleMetaphone::new(Some(SOUND_LENGTH)).encode(letters)
}

/// The limits were measured on 145,000 real edits and misheard sentences:
/// looser learns rewrites, stricter misses names.
fn sounds_like(heard: &str, meant: &str) -> bool {
    if !heard.is_ascii() || !meant.is_ascii() {
        return false;
    }
    let (a, b) = (sound(heard), sound(meant));
    let respelled = strsim::normalized_levenshtein(heard, meant);
    if a == b {
        respelled >= 0.4
    } else {
        respelled >= 0.5 && strsim::levenshtein(&a, &b) * 3 <= a.len().max(b.len())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/text/learning.rs"]
mod tests;
