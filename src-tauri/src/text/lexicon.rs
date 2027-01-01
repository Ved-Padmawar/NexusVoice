//! English as everyone writes it: a word in here is never a misheard name.

use super::dictionary_engine::is_stopword;

/// Lowercase, one a line, sorted by bytes, so a lookup needs no memory of its own.
const COMMON: &str = include_str!("lexicon/common.txt");
/// Well-known people, places and brands that are not also common words.
const NAMES: &str = include_str!("lexicon/names.txt");

fn holds(list: &str, word: &str) -> bool {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = usize::midpoint(low, high);
        let start = list[..middle].rfind('\n').map_or(0, |i| i + 1);
        let end = list[middle..].find('\n').map_or(list.len(), |i| middle + i);
        match list[start..end].cmp(word) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => low = end + 1,
            std::cmp::Ordering::Greater => high = start,
        }
    }
    false
}

/// Whether `list` holds every part of `word`, in any case, possessive or not.
fn holds_word(list: &str, word: &str) -> bool {
    let word = word.to_lowercase().replace('’', "'");
    let word = word.strip_suffix("'s").unwrap_or(&word);
    word.split('-').all(|part| holds(list, part))
}

pub fn is_common(word: &str) -> bool {
    is_stopword(&word.to_lowercase()) || holds_word(COMMON, word)
}

pub fn is_known(word: &str) -> bool {
    is_common(word) || holds_word(NAMES, word)
}
