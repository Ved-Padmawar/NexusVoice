//! The most likely sequence of actions, by a linear-chain CRF.
//!
//! A deleted run stays deleted only if the model is sure of it: the chance of
//! every way to delete exactly those words, whatever happens around them.

use serde::Deserialize;

use super::network::ACTIONS;

/// The first state; every other one deletes the word.
pub const KEEP: usize = 0;
const NEVER: f64 = f64::NEG_INFINITY;

type States = [f64; ACTIONS];

#[derive(Deserialize)]
pub struct Crf {
    start: States,
    end: States,
    /// By the state before, then the state after.
    #[serde(rename = "trans")]
    transitions: [States; ACTIONS],
}

/// States that open a run or stand alone.
fn begins(state: usize) -> bool {
    matches!(state, 0 | 1 | 3 | 4 | 7 | 8 | 11)
}

/// States whose run must go on.
fn is_open(state: usize) -> bool {
    matches!(state, 4 | 5 | 8 | 9 | 11 | 12)
}

fn may_follow(before: usize, after: usize) -> bool {
    match before {
        4 | 5 => matches!(after, 5 | 6),
        8 | 9 => matches!(after, 9 | 10),
        11 | 12 => matches!(after, 12 | 13),
        1 | 2 => after == 2 || begins(after),
        13 | 14 => after == 14 || begins(after),
        _ => begins(after),
    }
}

impl Crf {
    /// These weights with the impossible sequences ruled out, and `keep_bias`
    /// against starting to delete.
    pub fn constrained(&self, keep_bias: f64) -> Self {
        let bias = |state| if state == KEEP { 0. } else { keep_bias };
        Self {
            start: std::array::from_fn(|state| {
                if begins(state) {
                    self.start[state] - bias(state)
                } else {
                    NEVER
                }
            }),
            end: std::array::from_fn(|state| {
                if is_open(state) {
                    NEVER
                } else {
                    self.end[state]
                }
            }),
            transitions: std::array::from_fn(|before| {
                std::array::from_fn(|after| {
                    if !may_follow(before, after) {
                        NEVER
                    } else if before == KEEP {
                        self.transitions[before][after] - bias(after)
                    } else {
                        self.transitions[before][after]
                    }
                })
            }),
        }
    }

    /// The likeliest state of each word, keeping the runs that are deleted
    /// with a chance below `floor`.
    pub fn decode(&self, words: &[[f32; ACTIONS]], floor: f64) -> Vec<usize> {
        let mut path = self.likeliest(words);
        let after = self.after(words);
        let mut before = Vec::with_capacity(words.len());
        for (at, word) in words.iter().enumerate() {
            before.push(match at.checked_sub(1) {
                None => std::array::from_fn(|state| self.start[state] + f64::from(word[state])),
                Some(previous) => self.step(&before[previous], word),
            });
        }
        let total = log_sum((0..ACTIONS).map(|state| match before.last() {
            Some(last) => last[state] + self.end[state],
            None => NEVER,
        }));

        let mut start = 0;
        while start < path.len() {
            if path[start] == KEEP {
                start += 1;
                continue;
            }
            let end = (start..path.len())
                .find(|&at| path[at] == KEEP)
                .unwrap_or(path.len());
            let mut deleted = before[start];
            deleted[KEEP] = NEVER;
            for word in &words[start + 1..end] {
                deleted = self.step(&deleted, word);
                deleted[KEEP] = NEVER;
            }
            let chance = log_sum((0..ACTIONS).map(|state| deleted[state] + after[end - 1][state]));
            if (chance - total).exp() < floor {
                path[start..end].fill(KEEP);
            }
            start = end;
        }
        path
    }

    fn likeliest(&self, words: &[[f32; ACTIONS]]) -> Vec<usize> {
        let Some((first, rest)) = words.split_first() else {
            return Vec::new();
        };
        let mut scores: States =
            std::array::from_fn(|state| self.start[state] + f64::from(first[state]));
        let mut came_from = Vec::with_capacity(rest.len());
        for word in rest {
            let from: [usize; ACTIONS] = std::array::from_fn(|after| {
                best((0..ACTIONS).map(|before| scores[before] + self.transitions[before][after]))
            });
            scores = std::array::from_fn(|after| {
                scores[from[after]] + self.transitions[from[after]][after] + f64::from(word[after])
            });
            came_from.push(from);
        }
        let mut path = vec![best(
            (0..ACTIONS).map(|state| scores[state] + self.end[state]),
        )];
        for from in came_from.iter().rev() {
            path.push(from[path[path.len() - 1]]);
        }
        path.reverse();
        path
    }

    /// The summed chance of every path to `word`, by the state it ends in.
    fn step(&self, before: &States, word: &[f32; ACTIONS]) -> States {
        std::array::from_fn(|after| {
            f64::from(word[after])
                + log_sum((0..ACTIONS).map(|state| before[state] + self.transitions[state][after]))
        })
    }

    /// The summed chance of every path from each word on, by its state.
    fn after(&self, words: &[[f32; ACTIONS]]) -> Vec<States> {
        let mut chances = vec![self.end; words.len()];
        for at in (1..words.len()).rev() {
            let next = chances[at];
            chances[at - 1] = std::array::from_fn(|before| {
                log_sum((0..ACTIONS).map(|state| {
                    self.transitions[before][state] + f64::from(words[at][state]) + next[state]
                }))
            });
        }
        chances
    }
}

fn best(values: impl Iterator<Item = f64>) -> usize {
    let mut best = (KEEP, NEVER);
    for (index, value) in values.enumerate() {
        if value > best.1 {
            best = (index, value);
        }
    }
    best.0
}

fn log_sum(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(NEVER, |sum, value| {
        let (high, low) = (sum.max(value), sum.min(value));
        if low == NEVER {
            high
        } else {
            high + (low - high).exp().ln_1p()
        }
    })
}

#[cfg(test)]
#[path = "../../../tests/unit/text/cleanup/crf.rs"]
mod tests;
