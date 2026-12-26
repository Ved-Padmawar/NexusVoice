//! Vetoes over what the model would delete. They only ever put words back:
//! ones the sentence needs, whatever the model thinks of them.

use std::collections::HashSet;

use super::words::{bare, ends_sentence, is_capitalized, without_closers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Keep,
    /// "um", "you know"
    Filler,
    /// "we need we need": the words are begun again.
    Restart,
    /// "at two, actually three": the words are taken back.
    Correction,
}

impl Action {
    pub fn of(state: usize) -> Self {
        match state {
            3..=6 => Self::Filler,
            7..=10 => Self::Restart,
            11.. => Self::Correction,
            _ => Self::Keep,
        }
    }

    pub fn deletes(self) -> bool {
        self != Self::Keep
    }
}

/// The words of the user's own spellings, which only a repeat or a correction
/// removes.
pub struct Protected(HashSet<String>);

impl Protected {
    pub fn new(vocabulary: &[String]) -> Self {
        let words = vocabulary.iter().flat_map(|term| term.split_whitespace());
        Self(
            words
                .map(bare)
                .filter(|word| word.chars().count() > 1)
                .collect(),
        )
    }

    fn contains(&self, word: &str) -> bool {
        self.0.contains(&bare(word))
    }
}

/// Written the way it is for a reason: a link, a path, code, a number.
pub fn is_technical(word: &str) -> bool {
    // Not a word cut short: "need-".
    let word = word.trim_end_matches('-');
    let camel_case = || {
        word.chars()
            .zip(word.chars().skip(1))
            .any(|(a, b)| a.is_lowercase() && b.is_uppercase())
    };
    let dotted = || {
        let parts = word.split('.');
        parts.filter(|p| p.contains(char::is_alphanumeric)).count() > 1
    };
    word.contains(['@', '/', '\\', '_', '`', '-'])
        || has_digit(word) && !bare(word).chars().all(|c| c.is_ascii_digit())
        || camel_case()
        || dotted()
}

pub fn has_digit(word: &str) -> bool {
    word.contains(char::is_numeric)
}

fn is_negation(word: &str) -> bool {
    const NEGATIONS: &[&str] = &[
        "no", "not", "never", "none", "nothing", "nobody", "cannot", "neither", "nor", "without",
    ];
    NEGATIONS.contains(&word) || word.ends_with("n't")
}

/// "no, no" is meant; "can't, can't" is a stutter.
fn is_emphatic(word: &str) -> bool {
    matches!(word, "no" | "not" | "never")
}

fn is_number_word(word: &str) -> bool {
    const NUMBERS: &[&str] = &[
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "thirty",
        "forty",
        "fifty",
        "sixty",
        "seventy",
        "eighty",
        "ninety",
        "hundred",
        "thousand",
        "million",
        "billion",
    ];
    word.split('-').all(|part| NUMBERS.contains(&part))
}

struct Line<'a> {
    words: &'a [&'a str],
    /// `words` as they are compared.
    bare: Vec<String>,
    actions: &'a mut [Action],
    protected: &'a Protected,
}

/// Put back the words of `actions` that must stay.
pub fn enforce(words: &[&str], actions: &mut [Action], protected: &Protected) {
    let mut line = Line {
        bare: words.iter().map(|word| bare(word)).collect(),
        words,
        actions,
        protected,
    };
    line.review_runs();
    line.keep_unrepeated_starts();
    line.keep_i_mean();
    // Better a filler than nothing.
    if line.actions.iter().all(|action| action.deletes()) {
        line.actions.fill(Action::Keep);
    }
}

impl Line<'_> {
    fn review_runs(&mut self) {
        let mut start = 0;
        while start < self.words.len() {
            if !self.actions[start].deletes() {
                start += 1;
                continue;
            }
            let end = self.end_of_run(start);
            if let Some(sentence_end) = self.lost_sentence_end(start, end) {
                self.actions[start..=sentence_end].fill(Action::Keep);
                start = sentence_end + 1;
                continue;
            }
            if self.must_stay(start, end) {
                self.actions[start..end].fill(Action::Keep);
            }
            start = end;
        }
    }

    /// Fillers are judged apart from a restart or correction beside them, so
    /// a word that must stay in one never saves the other.
    fn end_of_run(&self, start: usize) -> usize {
        let fillers = self.actions[start] == Action::Filler;
        (start..self.words.len())
            .find(|&at| {
                if fillers {
                    self.actions[at] != Action::Filler
                } else {
                    !self.actions[at].deletes()
                }
            })
            .unwrap_or(self.words.len())
    }

    /// The end of a sentence that began before the run and would lose more
    /// than fillers or a repeat.
    fn lost_sentence_end(&self, start: usize, end: usize) -> Option<usize> {
        let before = (0..start).rfind(|&at| !self.actions[at].deletes())?;
        if ends_sentence(self.words[before]) {
            return None;
        }
        let last = (start..end).find(|&at| ends_sentence(self.words[at]))?;
        if self.actions[start..=last]
            .iter()
            .all(|a| *a == Action::Filler)
        {
            return None;
        }
        let length = last + 1 - start;
        let repeated = self.is_said_at(start, length, end)
            && (length > 1 || !is_emphatic(&self.bare[start]) && ends_sentence(self.words[end]));
        (!repeated).then_some(last)
    }

    /// Whether the `length` words at `start` are said again, and kept, at `again`.
    fn is_said_at(&self, start: usize, length: usize, again: usize) -> bool {
        again + length <= self.words.len()
            && (0..length).all(|n| {
                !self.bare[start + n].is_empty()
                    && self.bare[start + n] == self.bare[again + n]
                    && !self.actions[again + n].deletes()
            })
    }

    fn must_stay(&self, start: usize, end: usize) -> bool {
        if self.ends_with_actually(start, end)
            || self.ends_one_clause_and_begins_another(start, end)
        {
            return true;
        }
        let repeated = self.repeated(start, end);
        (start..end).any(|at| {
            self.quotes(at)
                || self.is_verb_like(at)
                || self.is_la_la(at)
                || !repeated[at - start]
                    && self.is_protected(at)
                    && !(self.actions[at] == Action::Correction && self.is_replaced(start, end, at))
        })
    }

    fn is_protected(&self, at: usize) -> bool {
        const SOUNDS: &[&str] = &["uh-huh", "mm-hmm", "mm-hm", "uh-uh"];
        let (word, bare) = (self.words[at], self.bare[at].as_str());
        self.protected.contains(word)
            || !SOUNDS.contains(&bare)
                && (is_technical(word) || has_digit(word) || is_negation(bare))
    }

    /// "it was, like, great" but "I was like, wait".
    fn quotes(&self, at: usize) -> bool {
        const BEFORE: &[&str] = &[
            "am", "is", "are", "was", "were", "be", "been", "i'm", "he's", "she's", "it's",
            "we're", "they're", "you're", "say", "says", "said", "go", "goes", "went",
        ];
        const AFTER: &[&str] = &[
            "i", "we", "you", "he", "she", "they", "it", "let's", "wait", "stop", "hey", "wow",
            "oh", "what", "why", "how",
        ];
        self.is_like(at)
            && BEFORE.contains(&self.bare[at - 1].as_str())
            && (self.words[at + 1].starts_with(['"', '“', '‘'])
                || AFTER.contains(&self.bare[at + 1].as_str()))
    }

    /// "like" with a word on both sides.
    fn is_like(&self, at: usize) -> bool {
        at > 0 && at + 1 < self.words.len() && self.bare[at] == "like"
    }

    /// "I do like the", "you really like it".
    fn is_verb_like(&self, at: usize) -> bool {
        const OBJECTS: &[&str] = &[
            "the", "this", "that", "these", "those", "it", "them", "him", "her", "us", "me", "you",
            "my", "our", "your", "his", "its", "their",
        ];
        const NOT_GERUNDS: &[&str] = &["anything", "everything", "nothing", "something"];
        const MODALS: &[&str] = &[
            "to", "let's", "lets", "can", "could", "will", "would", "shall", "should", "may",
            "might", "must",
        ];
        if !self.is_like(at) || !self.runs_on(at - 1) {
            return false;
        }
        let object = self.bare[at + 1].as_str();
        let definite = OBJECTS.contains(&object)
            || object.len() >= 5 && object.ends_with("ing") && !NOT_GERUNDS.contains(&object);
        let any = definite || matches!(object, "a" | "an");
        let subject = at
            .checked_sub(2)
            .filter(|&two_before| self.runs_on(two_before))
            .map(|two_before| self.bare[two_before].as_str());
        match self.bare[at - 1].as_str() {
            "don't" | "doesn't" | "didn't" => any,
            "do" | "does" | "did" => {
                definite && subject.is_some_and(|word| !MODALS.contains(&word))
            }
            "actually" | "really" => {
                any && matches!(subject, Some("i" | "you" | "we" | "they" | "who"))
            }
            _ => false,
        }
    }

    /// Nothing sets the word off from the next.
    fn runs_on(&self, at: usize) -> bool {
        self.words[at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '\'' | '’'))
    }

    fn is_la_la(&self, at: usize) -> bool {
        let la = |at: usize| self.bare.get(at).is_some_and(|word| word == "la");
        la(at) && (la(at + 1) || at > 0 && la(at - 1))
    }

    /// "archive all that, that sounds good": one word ends a clause and the
    /// same one begins the next.
    fn ends_one_clause_and_begins_another(&self, start: usize, end: usize) -> bool {
        const NO_VERB: &[&str] = &[
            "and", "but", "or", "nor", "so", "yet", "if", "when", "whenever", "while", "because",
            "since", "although", "though", "unless", "until", "whereas", "whether", "where", "i",
            "you", "he", "she", "we", "they", "who", "the", "a", "an", "am", "is", "are", "was",
            "were",
        ];
        const PREPOSITIONS: &[&str] = &["at", "by", "for", "from", "in", "of", "on", "to", "with"];
        const NOT_A_VERB: &[&str] = &[
            "i", "you", "he", "she", "we", "they", "the", "a", "an", "my", "our", "your", "his",
            "her", "their",
        ];
        if end - start != 1 || start == 0 || end + 1 >= self.words.len() {
            return false;
        }
        let before = self.bare[start - 1].as_str();
        self.words[start].ends_with(',')
            && matches!(self.bare[start].as_str(), "it" | "that" | "this")
            && self.bare[start] == self.bare[end]
            && self.words[start - 1].ends_with(char::is_alphanumeric)
            && !NO_VERB.contains(&before)
            && !(start == 1 && PREPOSITIONS.contains(&before))
            && !NOT_A_VERB.contains(&self.bare[end + 1].as_str())
    }

    /// "it works, actually." takes nothing back.
    fn ends_with_actually(&self, start: usize, end: usize) -> bool {
        let last = without_closers(self.words[end - 1]);
        end - start >= 2
            && self.actions[start..end].contains(&Action::Correction)
            && self.bare[end - 1] == "actually"
            && (end == self.words.len() || last.ends_with(['.', '?', '!', ';', ':']))
    }

    /// Whether what follows the run stands in for its word at `at`: a number
    /// for a number, a name for a name.
    fn is_replaced(&self, start: usize, end: usize, at: usize) -> bool {
        const QUESTIONS: &[&str] = &["what", "why", "how", "where", "who", "when"];
        const TAKES_BACK: &[&str] = &["wait", "sorry", "mean", "meant", "instead", "rather"];
        let Some(&right) = self.words.get(end) else {
            return false;
        };
        let (word, right_bare) = (self.words[at], self.bare[end].as_str());
        let names = is_capitalized(word) && is_capitalized(right);
        // "three, no wait, four"
        let takes_back = || {
            self.bare[at] == "no"
                && !QUESTIONS.contains(&right_bare)
                && self.bare[start..end]
                    .iter()
                    .any(|word| TAKES_BACK.contains(&word.as_str()))
        };
        if is_negation(&self.bare[at]) && !is_negation(right_bare) && !takes_back() {
            return false;
        }
        if has_digit(word) && !has_digit(right) && !is_number_word(right_bare) {
            return false;
        }
        if is_technical(word) && !is_technical(right) && !names {
            return false;
        }
        !self.protected.contains(word)
            || self.protected.contains(right)
            || is_technical(right)
            || names
    }

    /// Which words of the run are said again right after it, once or in steps
    /// ("I, I don't, I don't"), with fillers in between.
    fn repeated(&self, start: usize, end: usize) -> Vec<bool> {
        let length = end - start;
        // From each word, where the step that leads to the end of the run goes.
        let mut step = vec![None; length];
        let leads_on = |step: &[Option<usize>], at: usize| at == length || step[at].is_some();
        for at in (0..length).rev() {
            step[at] = if self.actions[start + at] == Action::Filler && leads_on(&step, at + 1) {
                Some(at + 1)
            } else {
                (at + 1..=length).rev().find(|&next| {
                    leads_on(&step, next)
                        && self.is_said_at(start + at, next - at, end)
                        && !(next - at == 1 && is_emphatic(&self.bare[start + at]))
                })
            };
        }
        let mut repeated = vec![false; length];
        let mut at = step.iter().position(Option::is_some).unwrap_or(length);
        while let Some(next) = step.get(at).copied().flatten() {
            if self.is_said_at(start + at, next - at, end) {
                repeated[at..next].fill(true);
            }
            at = next;
        }
        repeated
    }

    /// A restart goes only from where its words are begun again. The model
    /// takes more: "use the, the" would lose "use".
    fn keep_unrepeated_starts(&mut self) {
        let mut start = 0;
        while start < self.words.len() {
            if self.actions[start] != Action::Restart {
                start += 1;
                continue;
            }
            let end = (start..self.words.len())
                .find(|&at| !matches!(self.actions[at], Action::Restart | Action::Filler))
                .unwrap_or(self.words.len());
            let next = self.bare.get(end).map_or("", String::as_str);
            let begun_again = (start..end)
                .find(|&at| {
                    let word = self.bare[at].as_str();
                    self.actions[at] == Action::Restart
                        && !word.is_empty()
                        && (word == next || word.chars().count() > 1 && next.starts_with(word))
                })
                .unwrap_or(end);
            for action in &mut self.actions[start..begun_again] {
                if *action == Action::Restart {
                    *action = Action::Keep;
                }
            }
            start = end;
        }
    }

    /// "I mean" is a filler only when a comma sets it off, and never in "what
    /// I mean, though,".
    fn keep_i_mean(&mut self) {
        const BEFORE: &[&str] = &["when", "whenever", "what", "whatever", "if"];
        for at in 1..self.words.len() {
            let begun =
                || at > 1 && self.runs_on(at - 2) && BEFORE.contains(&self.bare[at - 2].as_str());
            if self.actions[at - 1] == Action::Filler
                && self.bare[at - 1] == "i"
                && self.bare[at] == "mean"
                && (!self.words[at].ends_with(',') || begun())
            {
                self.actions[at - 1..=at].fill(Action::Keep);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/text/cleanup/safety.rs"]
mod tests;
