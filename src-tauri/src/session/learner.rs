//! Learning from the user's edits: watch the field a transcript was pasted
//! into, and teach the dictionary the names they correct there.
//!
//! Nothing read leaves this PC or is kept, beyond the words learned.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::data::Database;
use crate::platform::field::Field;
use crate::settings::Settings;
use crate::text::dictionary::Dictionary;
use crate::text::dictionary_engine::MAX_SPAN;
use crate::text::learning::{edits, lesson, words, Edit};

use super::events::WordsLearned;

/// How long the transcript may take to show up in the field.
const ARRIVAL: Duration = Duration::from_secs(5);
/// Between two looks at the field, each a few milliseconds of work.
const LOOK: Duration = Duration::from_millis(250);
/// Left as it is this long, a correction is complete.
const AT_REST: Duration = Duration::from_secs(8);
/// Left as it is this long, the user is done with the transcript.
const DONE: Duration = Duration::from_secs(60);

/// Follows the newest paste only.
#[derive(Default)]
pub struct Learner {
    pastes: AtomicU64,
}

impl Learner {
    /// Watch what becomes of `transcript`, just pasted, if the user wants that.
    pub fn follow(app: &AppHandle, transcript: &str) {
        if !app.state::<Settings>().learn_words() {
            return;
        }
        let paste = app.state::<Self>().pastes.fetch_add(1, Ordering::SeqCst) + 1;
        let (app, transcript) = (app.clone(), words(transcript));
        // Its own thread: a field answers only as fast as its app does.
        let spawned = std::thread::Builder::new()
            .name("learner".into())
            .spawn(move || {
                let is_newest = || app.state::<Self>().pastes.load(Ordering::SeqCst) == paste;
                watch(&transcript, is_newest, |edits| {
                    tauri::async_runtime::block_on(learn(&app, edits));
                });
            });
        if let Err(e) = spawned {
            log::warn!("could not watch the pasted text: {e}");
        }
    }
}

async fn learn(app: &AppHandle, edits: &[Edit]) {
    let Ok(pool) = app.state::<Database>().pool().await else {
        return;
    };
    match app.state::<Dictionary>().learn(&pool, edits).await {
        Ok(learned) if learned.is_empty() => {}
        Ok(learned) => {
            log::info!("learned {} spellings from an edit", learned.len());
            let _ = WordsLearned(learned).emit(app);
        }
        Err(e) => log::warn!("could not save what an edit taught: {e}"),
    }
}

/// Call `learn` with the user's edits to `transcript` in the focused field,
/// each time they come to rest.
fn watch(transcript: &[String], is_newest: impl Fn() -> bool, mut learn: impl FnMut(&[Edit])) {
    let pasted_at = Instant::now();
    let (field, mut seen) = loop {
        std::thread::sleep(LOOK);
        if !is_newest() || pasted_at.elapsed() > ARRIVAL {
            return;
        }
        let Some(field) = Field::focused() else {
            continue;
        };
        let text = field.text().unwrap_or_default();
        if let Some(seen) = Seen::new(words(&text), transcript, Instant::now()) {
            break (field, seen);
        }
    };
    let mut watching = true;
    while watching {
        std::thread::sleep(LOOK);
        watching = is_newest()
            && field
                .text()
                .is_some_and(|text| seen.look(&words(&text), Instant::now()));
        if !watching || seen.changed_at.elapsed() > AT_REST {
            let edits = seen.take_edits();
            if !edits.is_empty() {
                learn(&edits);
            }
        }
    }
}

/// The field's words as pasted, and the edits to them as last seen.
struct Seen {
    before: Vec<String>,
    /// The transcript's place in `before`.
    pasted: Range<usize>,
    edits: Vec<Edit>,
    changed_at: Instant,
    /// Two looks in a row saw `edits`, so none is half a word being typed.
    settled: bool,
    taken: bool,
}

impl Seen {
    /// `None` until the field holds the transcript.
    fn new(field: Vec<String>, transcript: &[String], at: Instant) -> Option<Self> {
        if transcript.is_empty() {
            return None;
        }
        // The last one: the same words may have been dictated before.
        let start = field
            .windows(transcript.len())
            .rposition(|words| words == transcript)?;
        Some(Self {
            before: field,
            pasted: start..start + transcript.len(),
            edits: Vec::new(),
            changed_at: at,
            settled: true,
            taken: false,
        })
    }

    /// Take in the field as it is `at` this moment. False once there is
    /// nothing more to wait for.
    fn look(&mut self, field: &[String], at: Instant) -> bool {
        // Gone: what was there before is what the user meant.
        let Some(edits) = edits(&self.before, &self.pasted, field) else {
            return false;
        };
        if edits == self.edits {
            self.settled = true;
            return at - self.changed_at < DONE;
        }
        if self.is_sent(&edits) {
            return false;
        }
        self.edits = edits;
        self.changed_at = at;
        self.settled = false;
        self.taken = false;
        true
    }

    /// Whether a transcript of a few words, once corrected, made way for
    /// unrelated ones: a placeholder, or the next message.
    fn is_sent(&self, edits: &[Edit]) -> bool {
        let teaches = |edits: &[Edit]| edits.iter().any(|edit| lesson(edit).is_some());
        self.pasted.len() <= MAX_SPAN
            && self.settled
            && !edits.is_empty()
            && teaches(&self.edits)
            && !teaches(edits)
    }

    /// The edits, unless they were taken or one is still being typed.
    fn take_edits(&mut self) -> Vec<Edit> {
        if !self.settled || self.taken {
            return Vec::new();
        }
        self.taken = true;
        self.edits.clone()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session/learner.rs"]
mod tests;
