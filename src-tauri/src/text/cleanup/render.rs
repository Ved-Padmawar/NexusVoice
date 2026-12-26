//! The words that stay, with the punctuation and capitals the model gives
//! them now that others are gone.

use serde::Deserialize;

use super::network::{Scores, CASES, PROJECTED};
use super::safety::{has_digit, is_technical, Action};
use super::words::{bare, ends_sentence, is_capitalized, without_closers, Word};

const MARKS: usize = 9;

/// Scores each mark from the word's projection, the next word's, and three
/// facts about what is between them.
#[derive(Deserialize)]
pub struct Punctuation {
    weight: [Vec<f32>; MARKS],
    bias: [f32; MARKS],
}

/// How sure the model must be of each kind of edit.
#[derive(Deserialize)]
pub struct Floors {
    #[serde(rename = "min_punct_edit_prob")]
    pub mark_at_cut: f64,
    #[serde(rename = "min_nonseam_punct_edit_prob")]
    pub mark_elsewhere: f64,
    #[serde(rename = "min_case_edit_prob")]
    pub case: f64,
}

mod mark {
    pub const KEEP: usize = 0;
    pub const STRIP: usize = 1;
    pub const PERIOD: usize = 3;
    pub const QUESTION: usize = 4;
    pub const LINE: usize = 7;
    pub const BULLET: usize = 8;
}

mod case {
    pub const KEEP: usize = 0;
    pub const CAPITALIZE: usize = 1;
    pub const LOWER: usize = 2;
    pub const ALL_CAPITALS: usize = 3;
}

/// The likeliest edit, or none if its chance is below `floor`.
fn edit(scores: &[f32], floor: f64) -> usize {
    let (likeliest, best) =
        (0..)
            .zip(scores.iter().copied())
            .fold((0, f32::NEG_INFINITY), |best, score| {
                if score.1 > best.1 {
                    score
                } else {
                    best
                }
            });
    let total: f64 = scores.iter().map(|&s| f64::from(s - best).exp()).sum();
    if total.recip() >= floor {
        likeliest
    } else {
        0
    }
}

fn with_case(word: &str, edit: usize) -> String {
    let mut chars = word.chars();
    let first = chars.next();
    match edit {
        case::CAPITALIZE => first
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(chars)
            .collect(),
        case::LOWER => first
            .into_iter()
            .flat_map(char::to_lowercase)
            .chain(chars)
            .collect(),
        case::ALL_CAPITALS => word.to_uppercase(),
        _ => word.to_string(),
    }
}

/// The word and the gap after it, once `edit` gave it another mark.
fn with_mark(word: &str, gap: &str, edit: usize) -> (String, String) {
    if edit == mark::KEEP {
        return (word.to_string(), gap.to_string());
    }
    let (inner, closers) = word.split_at(without_closers(word).len());
    let inner = inner.trim_end_matches([',', '.', '?', '!', ';', ':', '—', '–']);
    let new = ["", "", ",", ".", "?", "!", ":", "", ""][edit];
    let gap = match edit {
        mark::LINE => "\n".to_string(),
        mark::BULLET => "\n- ".to_string(),
        // The mark replaces a dash.
        _ if gap.contains(['—', '–', '-']) => " ".to_string(),
        _ => gap.to_string(),
    };
    (format!("{inner}{new}{closers}"), gap)
}

fn has_mark(word: &Word) -> bool {
    without_closers(word.text).ends_with([',', '.', '?', '!', ';', ':']) || has_dash(word)
}

fn has_dash(word: &Word) -> bool {
    word.gap.contains(['—', '–']) || word.gap.contains("--")
}

/// No sentence ends between these words: "the" and its noun, or "to is" of a
/// clause cut short.
fn runs_into(word: &str, next: &str, after_question_word: bool) -> bool {
    const PREPOSITIONS: &[&str] = &[
        "about", "against", "among", "at", "between", "by", "despite", "during", "for", "from",
        "in", "into", "of", "on", "onto", "through", "to", "toward", "towards", "under", "upon",
        "via", "with", "within", "without",
    ];
    const AUXILIARIES: &[&str] = &[
        "am",
        "is",
        "are",
        "was",
        "were",
        "be",
        "isn't",
        "aren't",
        "wasn't",
        "weren't",
        "do",
        "does",
        "did",
        "don't",
        "doesn't",
        "didn't",
        "have",
        "has",
        "had",
        "haven't",
        "hasn't",
        "hadn't",
        "can",
        "can't",
        "cannot",
        "could",
        "couldn't",
        "should",
        "shouldn't",
        "would",
        "wouldn't",
        "will",
        "won't",
        "shall",
        "may",
        "might",
        "must",
    ];
    let bare_word = bare(word);
    matches!(bare_word.as_str(), "the" | "an")
        || word == "a"
        || !after_question_word
            && PREPOSITIONS.contains(&bare_word.as_str())
            && AUXILIARIES.contains(&bare(next).as_str())
}

impl Punctuation {
    /// The mark after the word at `at`, whose next word that stays is at `next`.
    fn scores(
        &self,
        words: &[Word],
        scores: &[Scores],
        at: usize,
        next: Option<usize>,
    ) -> [f32; MARKS] {
        let flag = |on| f32::from(u8::from(on));
        let removed = &words[at + 1..next.unwrap_or(words.len())];
        let facts = [
            flag(!removed.is_empty()),
            flag(words[at].text.ends_with(',') || has_dash(&words[at])),
            flag(removed.iter().any(|word| ends_sentence(word.text))),
        ];
        let right = next.map_or([0.; PROJECTED], |next| scores[next].right);
        let features = || scores[at].left.iter().chain(&right).chain(&facts);
        std::array::from_fn(|mark| {
            let weighed = self.weight[mark].iter().zip(features()).map(|(w, x)| w * x);
            self.bias[mark] + weighed.sum::<f32>()
        })
    }
}

/// Write out the words `actions` keeps. A transcript that came `punctuated`
/// gets new marks only where words are gone or it already had one.
pub fn render(
    words: &[Word],
    scores: &[Scores],
    actions: &[Action],
    punctuation: &Punctuation,
    floors: &Floors,
    punctuated: bool,
) -> String {
    let kept: Vec<usize> = (0..words.len())
        .filter(|&at| !actions[at].deletes())
        .collect();
    let mut out = String::new();
    let mut starts_sentence = true;
    let mut after_colon = false;
    let mut after_question_word = false;
    let mut previous_end = 0;
    for (n, &at) in kept.iter().enumerate() {
        let word = &words[at];
        let next = kept.get(n + 1).copied();
        let cut = next.unwrap_or(words.len()) > at + 1;
        after_question_word |= matches!(
            bare(word.text).as_str(),
            "what" | "which" | "who" | "whom" | "where" | "whatever" | "whichever"
        );

        let mut mark = mark::KEEP;
        if !is_technical(word.text) {
            let mut marks = punctuation.scores(words, scores, at, next);
            for (edit, score) in marks.iter_mut().enumerate().skip(1) {
                let allowed = if punctuated {
                    (cut || has_mark(word)) && (mark::STRIP..=mark::QUESTION).contains(&edit)
                } else {
                    cut || !has_mark(word) && (mark::STRIP + 1..=mark::QUESTION).contains(&edit)
                };
                if !allowed || next.is_none() && edit >= mark::LINE {
                    *score = f32::NEG_INFINITY;
                }
            }
            let elsewhere = punctuated && !cut;
            mark = edit(
                &marks,
                if elsewhere {
                    floors.mark_elsewhere
                } else {
                    floors.mark_at_cut
                },
            );
        }
        let ends_here = matches!(mark, mark::PERIOD | mark::QUESTION);
        if ends_here
            && !cut
            && !has_mark(word)
            && next.is_some_and(|next| runs_into(word.text, words[next].text, after_question_word))
        {
            mark = mark::KEEP;
        }

        let mut case = case::KEEP;
        if !is_technical(word.text) && !has_digit(word.text) {
            let lost_capital = words[previous_end..at]
                .iter()
                .any(|w| is_capitalized(w.text));
            case = edit(&scores[at].case, floors.case);
            if case == case::CAPITALIZE && !starts_sentence && !after_colon {
                case = case::KEEP;
            }
            if starts_sentence && lost_capital && case != case::ALL_CAPITALS {
                case = case::CAPITALIZE;
            }
        }

        // After the last word that stays, the line ends as it did.
        let gap = match (next, words.last()) {
            (None, Some(last)) => last.gap,
            _ => word.gap,
        };
        let (text, gap) = with_mark(&with_case(word.text, case), gap, mark);
        starts_sentence = gap.contains('\n') || ends_sentence(&text);
        after_colon = without_closers(&text).ends_with(':');
        if starts_sentence || after_colon {
            after_question_word = false;
        }
        previous_end = at + 1;
        out.push_str(&text);
        out.push_str(&gap);
    }
    out
}

const _: () = assert!(CASES == case::ALL_CAPITALS + 1);
