//! A line as the words the model tags, each with what separates it from the
//! next. Joined again they are the line, unchanged.

pub struct Word<'a> {
    pub text: &'a str,
    pub gap: &'a str,
}

const DASHES: [char; 2] = ['—', '–'];

pub fn split(line: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let token = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let opaque =
            rest[..token].contains("://") || rest[..token].contains('@') || rest.starts_with("--");
        let end = if opaque {
            token
        } else {
            let first = rest.chars().next().map_or(0, char::len_utf8);
            rest[first..token]
                .find(DASHES)
                .into_iter()
                .chain(rest[first..token].find("--"))
                .min()
                .map_or(token, |at| first + at)
        };
        let (text, after) = rest.split_at(end);
        let spaced = after.strip_prefix("--").unwrap_or(after);
        let spaced = spaced.trim_start_matches(|c: char| c.is_whitespace() || DASHES.contains(&c));
        let (gap, next) = after.split_at(after.len() - spaced.len());
        words.push(Word { text, gap });
        rest = next;
    }
    words
}

/// A word as the rules compare it: lowercase, without the punctuation around
/// it, and with a plain apostrophe. A dash at its end is that of a word cut
/// short: "we need- we need".
pub fn bare(word: &str) -> String {
    word.trim_matches(|c| "\"'()[]{}“”‘’`".contains(c))
        .trim_end_matches(|c| ",.?!;:-".contains(c))
        .to_lowercase()
        .replace('’', "'")
}

/// `word` without the quotes and brackets that close after its punctuation.
pub fn without_closers(word: &str) -> &str {
    word.trim_end_matches(['"', '\'', '”', '’', ')', ']', '}', '»'])
}

pub fn ends_sentence(word: &str) -> bool {
    without_closers(word).ends_with(['.', '?', '!'])
}

pub fn is_capitalized(word: &str) -> bool {
    word.trim_start_matches(['"', '\'', '(', '[', '{', '“', '‘', '«'])
        .starts_with(char::is_uppercase)
}
