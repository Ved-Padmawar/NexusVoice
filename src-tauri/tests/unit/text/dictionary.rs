use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

use super::{Dictionary, DictionaryError};
use crate::data::connection::init_database;
use crate::data::dictionary::DictionaryEntry;
use crate::text::learning::Edit;

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("pool");
    init_database(&pool).await.expect("migrations");
    pool
}

/// What the windows see, sorted by term.
fn listed(dictionary: &Dictionary) -> Vec<DictionaryEntry> {
    let mut entries: Vec<_> = dictionary
        .entries
        .read(|entries| entries.0.values().cloned().collect());
    entries.sort_unstable_by(|a, b| a.term.cmp(&b.term));
    entries
}

fn id_of(dictionary: &Dictionary, term: &str) -> i64 {
    listed(dictionary)
        .into_iter()
        .find(|e| e.term == term)
        .expect("listed")
        .id
}

#[tokio::test]
async fn blank_and_overlong_entries_are_rejected_and_others_trimmed() {
    let pool = pool().await;
    let dictionary = Dictionary::new();

    for (term, replacement) in [("  ", "Zoom"), ("zoom", " "), ("a b c d", "x")] {
        let result = dictionary.save(&pool, None, term, replacement).await;
        assert!(
            matches!(result, Err(DictionaryError::Invalid(_))),
            "{term:?}"
        );
    }
    dictionary
        .save(&pool, None, " zoom ", " Zoom ")
        .await
        .expect("save");
    let saved = &listed(&dictionary)[0];
    assert_eq!(
        (saved.term.as_str(), saved.replacement.as_str()),
        ("zoom", "Zoom")
    );
}

#[tokio::test]
async fn a_term_matching_another_entry_is_a_duplicate_but_a_rename_keeps_its_row() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    dictionary
        .save(&pool, None, "next js", "Next.js")
        .await
        .expect("first");
    let next = id_of(&dictionary, "next js");
    dictionary
        .save(&pool, None, "zoom", "Zoom")
        .await
        .expect("second");

    let Err(DictionaryError::Duplicate(message)) =
        dictionary.save(&pool, None, "NextJS", "Next.js").await
    else {
        panic!("a differently spaced and cased term is the same entry");
    };
    assert_eq!(message, "“NextJS” is already in your dictionary.");
    assert!(matches!(
        dictionary.save(&pool, Some(next), "ZOOM", "Zoom").await,
        Err(DictionaryError::Duplicate(_))
    ));

    dictionary
        .save(&pool, Some(next), "Next JS", "Next.js")
        .await
        .expect("rename");
    assert_eq!(id_of(&dictionary, "Next JS"), next);
    assert_eq!(listed(&dictionary).len(), 2);
}

#[tokio::test]
async fn a_saved_hit_is_counted_and_sent() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    let saved = dictionary
        .save(&pool, None, "teh", "the")
        .await
        .expect("save");

    assert_eq!(dictionary.correct(&pool, "teh cat", false).await, "the cat");

    assert_eq!(listed(&dictionary)[0].hits, 1);
    assert!(dictionary.entries.committed().rev > saved.rev);
}

#[tokio::test]
async fn a_hit_the_database_refused_is_neither_counted_nor_sent() {
    // Counted anyway, the window would show a use a restart takes back.
    let pool = pool().await;
    let dictionary = Dictionary::new();
    let saved = dictionary
        .save(&pool, None, "teh", "the")
        .await
        .expect("save");
    pool.close().await;

    assert_eq!(dictionary.correct(&pool, "teh cat", false).await, "the cat");

    assert_eq!(listed(&dictionary)[0].hits, 0);
    assert_eq!(dictionary.entries.committed(), saved);
}

#[tokio::test]
async fn a_model_expects_the_corrected_spellings_most_used_first() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    for (term, replacement) in [
        ("next js", "Next.js"),
        ("zoom", "Zoom"),
        ("zume", "Zoom"),
        ("teh", "the"),
        ("my address", "12 Long Street, Springfield"),
    ] {
        dictionary
            .save(&pool, None, term, replacement)
            .await
            .expect("save");
    }
    dictionary.correct(&pool, "zume", false).await;

    assert_eq!(dictionary.vocabulary(), ["Zoom", "Next.js"]);
}

fn edit(was: &str, now: &str) -> Edit {
    Edit {
        was: was.to_string(),
        now: now.to_string(),
        ..Edit::default()
    }
}

#[tokio::test]
async fn a_corrected_name_is_learned_once_and_then_corrects_dictations() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    let edits = [
        edit("cooper netties", "Kubernetes"),
        edit("quickly", "slowly"),
    ];

    let learned = dictionary.learn(&pool, &edits).await.expect("learn");
    assert_eq!(learned, ["Kubernetes"]);
    let again = dictionary.learn(&pool, &edits).await.expect("again");
    assert_eq!(again, [""; 0]);

    dictionary.load(&pool).await.expect("restart");
    assert!(listed(&dictionary)[0].learned);
    assert_eq!(
        dictionary
            .correct(&pool, "Ship it to cooper netties.", false)
            .await,
        "Ship it to Kubernetes."
    );
}

#[tokio::test]
async fn a_learned_word_the_user_rejects_is_never_learned_again() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    let (first, second) = (edit("vercell", "Vercel"), edit("soupabase", "Supabase"));
    let phrase = Edit {
        next: Some("code".to_string()),
        ..edit("cloud", "Claude")
    };
    let lessons = [first.clone(), second, phrase.clone()];
    dictionary.learn(&pool, &lessons).await.expect("learn");

    // Two are changed back in the text, the other deleted from the list.
    let undone = [
        edit(&first.now, &first.was),
        Edit {
            next: phrase.next.clone(),
            ..edit(&phrase.now, &phrase.was)
        },
    ];
    dictionary.learn(&pool, &undone).await.expect("undo");
    let id = id_of(&dictionary, "soupabase");
    dictionary.delete(&pool, id).await.expect("delete");

    let learned = dictionary.learn(&pool, &lessons).await.expect("relearn");
    assert_eq!(learned, [""; 0]);
    assert_eq!(listed(&dictionary), []);
}

#[tokio::test]
async fn correcting_a_learned_word_again_changes_its_entry() {
    let pool = pool().await;
    let dictionary = Dictionary::new();
    let heard = Edit {
        next: Some("code".to_string()),
        ..edit("cloud", "Claud")
    };
    let respelled = Edit {
        next: Some("code".to_string()),
        ..edit("Claud", "Claude")
    };
    let capital = Edit {
        previous: Some("Claude".to_string()),
        ..edit("code", "Code")
    };
    for (edit, learned) in [
        (heard, "Claud code"),
        (respelled, "Claude code"),
        (capital, "Claude Code"),
    ] {
        let edits = [edit];
        assert_eq!(dictionary.learn(&pool, &edits).await.unwrap(), [learned]);
    }
    assert_eq!(listed(&dictionary).len(), 1);
    assert_eq!(
        dictionary.correct(&pool, "Ask cloud code.", false).await,
        "Ask Claude Code."
    );

    // An entry added by hand is the user's own.
    let id = id_of(&dictionary, "cloud code");
    dictionary
        .save(&pool, Some(id), "cloud code", "Claude Code")
        .await
        .expect("save");
    let edits = [edit("Claude Code", "cloud code")];
    dictionary.learn(&pool, &edits).await.expect("learn");
    assert_eq!(listed(&dictionary).len(), 1);
}
