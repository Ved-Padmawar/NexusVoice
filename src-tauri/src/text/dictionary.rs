//! The user's dictionary: saved in SQLite, mirrored in memory so the finalize
//! step corrects a transcript without a query.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::data::dictionary::{CreateDictionaryEntry, DictionaryEntry, DictionaryRepository};
use crate::mirror::{Committed, Patch, Slice, Store};
use crate::text::dictionary_engine::{is_stopword, match_key, MAX_SPAN};
use crate::text::learning::{lesson, Edit, Lesson};
use crate::text::DictionaryCorrectionEngine;

/// The most spellings a model is told to expect. Each one costs it time, and
/// room for the text it was already given.
const MAX_VOCABULARY: usize = 100;

/// Why an entry was not saved. The messages are for the user.
#[derive(Debug)]
pub enum DictionaryError {
    Invalid(String),
    /// Another entry already matches the same spoken words.
    Duplicate(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for DictionaryError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// The trimmed term and replacement, or what is wrong with them.
fn validate(term: &str, replacement: &str) -> Result<(String, String), DictionaryError> {
    let (term, replacement) = (term.trim(), replacement.trim());
    if term.is_empty() {
        return Err(DictionaryError::Invalid(
            "Enter the word or phrase to correct.".to_string(),
        ));
    }
    if replacement.is_empty() {
        return Err(DictionaryError::Invalid(
            "Enter what it should be replaced with.".to_string(),
        ));
    }
    if term.split_whitespace().count() > MAX_SPAN {
        return Err(DictionaryError::Invalid(format!(
            "A term can be at most {MAX_SPAN} words long."
        )));
    }
    Ok((term.to_string(), replacement.to_string()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryResponse {
    pub id: i64,
    pub term: String,
    pub replacement: String,
    pub hits: i64,
    pub created_at: String,
    pub learned: bool,
}

impl From<DictionaryEntry> for DictionaryResponse {
    fn from(value: DictionaryEntry) -> Self {
        Self {
            id: value.id,
            term: value.term,
            replacement: value.replacement,
            hits: value.hits,
            created_at: value.created_at.to_string(),
            learned: value.learned,
        }
    }
}

/// Keyed by term, which the matcher reports its hits by.
#[derive(Clone, Default, PartialEq)]
struct Entries(HashMap<String, DictionaryEntry>);

impl Slice for Entries {
    /// Sorted by term, so rows hold still across edits.
    fn patch(&self) -> Patch {
        let mut value: Vec<DictionaryResponse> = self.0.values().cloned().map(Into::into).collect();
        value.sort_unstable_by(|a, b| a.term.cmp(&b.term));
        Patch::Dictionary(value)
    }
}

/// The entries change in memory only once the database holds the change.
pub struct Dictionary {
    entries: Store<Entries>,
    /// Held across each write and its database round trip, so two saves cannot
    /// both pass the duplicate check, and a hit is never counted twice.
    writing: Mutex<()>,
}

impl Dictionary {
    pub fn new() -> Self {
        Self {
            entries: Store::new(Entries::default()),
            writing: Mutex::new(()),
        }
    }

    pub async fn load(&self, pool: &SqlitePool) -> Result<(), sqlx::Error> {
        let _writing = self.writing.lock().await;
        let loaded = DictionaryRepository::new(pool.clone()).list_all().await?;
        let loaded = loaded.into_iter().map(|e| (e.term.clone(), e)).collect();
        self.entries.set(|entries| entries.0 = loaded);
        Ok(())
    }

    /// Add an entry, or with `id` edit that one in place: a rename keeps its
    /// id and use count, and makes a learned entry the user's own. The
    /// dictionary stays exactly as it was on any error.
    pub async fn save(
        &self,
        pool: &SqlitePool,
        id: Option<i64>,
        term: &str,
        replacement: &str,
    ) -> Result<Committed, DictionaryError> {
        let (term, replacement) = validate(term, replacement)?;
        let _writing = self.writing.lock().await;
        let key = match_key(&term);
        if self.entries.read(|entries| {
            entries
                .0
                .values()
                .any(|e| Some(e.id) != id && match_key(&e.term) == key)
        }) {
            return Err(DictionaryError::Duplicate(format!(
                "“{term}” is already in your dictionary."
            )));
        }

        let repo = DictionaryRepository::new(pool.clone());
        let input = CreateDictionaryEntry {
            term,
            replacement,
            learned: false,
        };
        Ok(self.write(&repo, id, input).await?.1)
    }

    /// Create an entry, or replace the one with `id`. The caller holds `writing`.
    async fn write(
        &self,
        repo: &DictionaryRepository,
        id: Option<i64>,
        input: CreateDictionaryEntry,
    ) -> Result<(DictionaryEntry, Committed), sqlx::Error> {
        let entry = match id {
            Some(id) => repo.update(id, input).await?,
            None => repo.create(input).await?,
        };
        let committed = self.entries.set(|entries| {
            entries.0.retain(|_, e| e.id != entry.id);
            entries.0.insert(entry.term.clone(), entry.clone());
        });
        Ok((entry, committed))
    }

    /// A deleted learned entry is not learned again.
    pub async fn delete(&self, pool: &SqlitePool, id: i64) -> Result<Committed, sqlx::Error> {
        let _writing = self.writing.lock().await;
        self.remove(&DictionaryRepository::new(pool.clone()), id)
            .await
    }

    /// The caller holds `writing`.
    async fn remove(&self, repo: &DictionaryRepository, id: i64) -> Result<Committed, sqlx::Error> {
        let learned = self.entries.read(|entries| {
            let entry = entries.0.values().find(|e| e.id == id && e.learned)?;
            Some(match_key(&entry.term))
        });
        match learned {
            Some(key) => repo.forget(id, &key).await?,
            None => {
                repo.delete_by_id(id).await?;
            }
        }
        Ok(self
            .entries
            .set(|entries| entries.0.retain(|_, e| e.id != id)))
    }

    /// Take from the user's `edits` of a pasted transcript what they teach.
    /// Returns the spellings learned. The user has the last word on a learned
    /// entry: a later correction of it changes it, and one that puts back what
    /// it replaced removes it. Entries added by hand are never touched.
    pub async fn learn(
        &self,
        pool: &SqlitePool,
        edits: &[Edit],
    ) -> Result<Vec<String>, sqlx::Error> {
        let _writing = self.writing.lock().await;
        let repo = DictionaryRepository::new(pool.clone());
        let mut learned = Vec::new();
        for edit in edits {
            let lesson = match self.entry_behind(edit) {
                Some((entry, now)) if puts_back(&entry, &now) => {
                    self.remove(&repo, entry.id).await?;
                    continue;
                }
                Some((entry, now)) => lesson(&Edit {
                    was: entry.term,
                    now,
                    ..Edit::default()
                }),
                None => lesson(edit),
            };
            let Some(Lesson { term, replacement }) = lesson else {
                continue;
            };
            let key = match_key(&term);
            let known = self.entries.read(|entries| {
                let same = |e: &&DictionaryEntry| match_key(&e.term) == key;
                entries.0.values().find(same).cloned()
            });
            let id = match known {
                Some(entry) if !entry.learned || entry.replacement == replacement => continue,
                Some(entry) => Some(entry.id),
                None if repo.is_forgotten(&key).await? => continue,
                None => None,
            };
            let input = CreateDictionaryEntry {
                term,
                replacement,
                learned: true,
            };
            let (entry, _) = self.write(&repo, id, input).await?;
            learned.push(entry.replacement);
        }
        Ok(learned)
    }

    /// The learned entry that wrote the words `edit` replaces, and what the
    /// user made of them.
    fn entry_behind(&self, edit: &Edit) -> Option<(DictionaryEntry, String)> {
        let itself = (edit.was.clone(), edit.now.clone());
        self.entries.read(|entries| {
            std::iter::once(itself)
                .chain(edit.phrases())
                .find_map(|(was, now)| {
                    let wrote = |e: &&DictionaryEntry| e.learned && e.replacement == was;
                    Some((entries.0.values().find(wrote)?.clone(), now))
                })
        })
    }

    /// The spellings a model should expect to hear, most used first. Not whole
    /// phrases, nor everyday words it knows.
    pub fn vocabulary(&self) -> Vec<String> {
        let mut entries: Vec<DictionaryEntry> = self
            .entries
            .read(|entries| entries.0.values().cloned().collect());
        entries.sort_unstable_by(|a, b| b.hits.cmp(&a.hits).then(a.id.cmp(&b.id)));
        let mut vocabulary = Vec::new();
        for DictionaryEntry { replacement, .. } in entries {
            let words = replacement.split_whitespace();
            if words.clone().count() <= MAX_SPAN
                && words.clone().any(|word| !is_stopword(&word.to_lowercase()))
                && !vocabulary.contains(&replacement)
            {
                vocabulary.push(replacement);
            }
        }
        vocabulary.truncate(MAX_VOCABULARY);
        vocabulary
    }

    /// Apply every correction to `text`, counting a hit for each term used. A
    /// `hinted` text comes from a model that knew the vocabulary, so a word
    /// that only resembles a term is another word.
    pub async fn correct(&self, pool: &SqlitePool, text: &str, hinted: bool) -> String {
        let entries = self
            .entries
            .read(|entries| entries.0.values().cloned().collect());
        let (corrected, matched) =
            DictionaryCorrectionEngine::new(entries, hinted).apply_to_text(text);
        if matched.is_empty() {
            return corrected;
        }

        // Like `save`: an edit reading the row back meanwhile would already
        // hold this hit, and count it again here.
        let _writing = self.writing.lock().await;
        // Counted in memory only once saved, so a restart never takes hits back.
        if let Err(e) = DictionaryRepository::new(pool.clone())
            .increment_hits_batch(&matched)
            .await
        {
            log::warn!("could not count dictionary hits: {e}");
            return corrected;
        }
        self.entries.set(|entries| {
            for term in &matched {
                if let Some(entry) = entries.0.get_mut(term) {
                    entry.hits += 1;
                }
            }
        });
        corrected
    }
}

/// Whether `now` is what a learned `entry` replaced. One that only changes
/// capitals replaced the same letters, so those must match as well.
fn puts_back(entry: &DictionaryEntry, now: &str) -> bool {
    let term = match_key(&entry.term);
    term == match_key(now) && (term != match_key(&entry.replacement) || entry.term == now)
}

#[cfg(test)]
#[path = "../../tests/unit/text/dictionary.rs"]
mod tests;
