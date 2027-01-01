use super::*;
use crate::data::dictionary::DictionaryEntry;

fn entry(id: i64, term: &str, replacement: &str) -> DictionaryEntry {
    DictionaryEntry {
        id,
        term: term.to_string(),
        replacement: replacement.to_string(),
        hits: 0,
        created_at: chrono::NaiveDateTime::default(),
        learned: false,
    }
}

fn engine(entries: Vec<DictionaryEntry>) -> DictionaryCorrectionEngine {
    DictionaryCorrectionEngine::new(entries, false)
}

// ── Exact matches ─────────────────────────────────────────────────────
#[test]
fn exact_match_wins() {
    let e = engine(vec![entry(1, "teh", "the")]);
    let r = e.correct("teh").expect("hit");
    assert!(r.exact);
    assert_eq!(r.replacement, "the");
}

#[test]
fn mixed_case_input_exact_matches() {
    let e = engine(vec![entry(1, "api", "API"), entry(2, "python", "Python")]);
    assert_eq!(e.correct("Api").unwrap().replacement, "API");
    assert_eq!(e.correct("Python").unwrap().replacement, "Python");
}

// ── Guards ────────────────────────────────────────────────────────────
#[test]
fn stopwords_never_corrected() {
    // Both names sound the same as the everyday word, one letter apart.
    let e = engine(vec![entry(1, "smale", "Smale"), entry(2, "fyrst", "Fyrst")]);
    assert!(e.correct("small").is_none());
    assert!(e.correct("first").is_none());
}

#[test]
fn short_words_no_fuzzy() {
    // One letter apart and the same sound, as many short words are.
    let e = engine(vec![entry(1, "john", "John")]);
    assert!(e.correct("jon").is_none());
}

#[test]
fn digit_tokens_skipped() {
    let e = engine(vec![entry(1, "gemma", "Gemma")]);
    assert!(e.correct("gemma4").is_none());
}

#[test]
fn all_uppercase_tokens_skipped() {
    let e = engine(vec![entry(1, "python", "Python")]);
    assert!(e.correct("PYTHON").is_none());
}

// ── apply_to_text ──────────────────────────────────────────────────────
#[test]
fn apply_to_text_corrects_words() {
    let e = engine(vec![entry(1, "teh", "the"), entry(2, "gonna", "going to")]);
    let (text, _) = e.apply_to_text("teh dog is gonna run");
    assert_eq!(text, "the dog is going to run");
}

#[test]
fn apply_to_text_preserves_punctuation() {
    let e = engine(vec![entry(1, "teh", "the")]);
    let (text, _) = e.apply_to_text("teh, dog.");
    assert_eq!(text, "the, dog.");
}

#[test]
fn apply_to_text_preserves_line_breaks() {
    let e = engine(vec![entry(1, "teh", "the")]);
    let (text, _) = e.apply_to_text("Notes:\n- teh dog\n\n- a  cat");
    assert_eq!(text, "Notes:\n- the dog\n\n- a  cat");
}

#[test]
fn apply_to_text_long_sentence() {
    let e = engine(vec![
        entry(1, "github", "GitHub"),
        entry(2, "api", "API"),
        entry(3, "json", "JSON"),
        entry(4, "url", "URL"),
    ]);
    let (text, _) =
        e.apply_to_text("so i was using the github api to fetch some json data from the url");
    assert_eq!(
        text,
        "so i was using the GitHub API to fetch some JSON data from the URL"
    );
}

#[test]
fn apply_to_text_returns_matched_terms() {
    let e = engine(vec![entry(1, "teh", "the"), entry(2, "gonna", "going to")]);
    let (_, terms) = e.apply_to_text("teh dog is gonna run");
    assert_eq!(terms, vec!["teh", "gonna"]);
}

// ── Phonetic fallback (Double Metaphone) ───────────────────────────────
// Catches sound-alike ASR errors that are spelled close, and only when one
// entry is the clear winner.

#[test]
fn a_sound_alike_misrecognition_is_corrected() {
    // This is exactly how ASR gets proper nouns wrong.
    let e = engine(vec![entry(1, "nexus", "Nexus")]);
    let r = e.correct("neksus").expect("phonetic hit");
    assert_eq!(r.replacement, "Nexus");
    assert!(!r.exact, "a phonetic match is not an exact match");
}

#[test]
fn an_ambiguous_phonetic_match_is_skipped() {
    // Two entries sounding alike means we cannot tell which was meant; leaving
    // the word alone beats silently picking the wrong one.
    let e = engine(vec![entry(1, "smith", "Smith"), entry(2, "smyth", "Smyth")]);
    assert!(e.correct("smythe").is_none());
}

#[test]
fn the_phonetic_fallback_respects_the_first_letter_constraint() {
    // They sound identical, but a first-letter jump is too risky a rewrite to
    // make automatically.
    let e = engine(vec![entry(1, "phonics", "Phonics")]);
    assert!(e.correct("fonics").is_none());
}

#[test]
fn a_real_word_only_spelled_or_only_sounding_like_a_term_stays() {
    let e = engine(vec![
        entry(1, "recoiled", "Recoiled"),
        entry(2, "theta", "Theta"),
        entry(3, "claude", "Claude"),
        entry(4, "Привет", "Привет"),
        // Sounds the same and is one letter off, but so is a word everyone uses.
        entry(5, "camro", "Camro"),
        // Two everyday words that only spell it together.
        entry(6, "meas", "Meese"),
    ]);
    let spoken = "I thought the clause was received on camera by me as, приветы";
    assert_eq!(e.apply_to_text(spoken).0, spoken);
}

#[test]
fn a_model_that_knew_the_terms_is_only_corrected_on_exact_ones() {
    let e = DictionaryCorrectionEngine::new(vec![entry(1, "nexus", "Nexus")], true);
    assert_eq!(e.apply_to_text("nexus's neksus").0, "Nexus's neksus");
}

// ── apply_to_text edges ───────────────────────────────────────────────

#[test]
fn apply_to_text_keeps_tokens_that_have_no_letters() {
    // Standalone numbers and symbols pass through untouched.
    let e = engine(vec![entry(1, "teh", "the")]);
    let (text, terms) = e.apply_to_text("42 -- teh 7");
    assert_eq!(text, "42 -- the 7");
    assert_eq!(terms, vec!["teh"]);
}

#[test]
fn apply_to_text_preserves_a_wrapping_quote_or_bracket() {
    // The prefix/suffix split must keep both sides of the word.
    let e = engine(vec![entry(1, "teh", "the")]);
    let (text, _) = e.apply_to_text("(teh) \"teh\"");
    assert_eq!(text, "(the) \"the\"");
}

#[test]
fn apply_to_text_reports_a_repeated_match_once_per_occurrence() {
    // Hit counting relies on this: three uses is three hits, not one.
    let e = engine(vec![entry(1, "api", "API")]);
    let (text, terms) = e.apply_to_text("the api and the api and the api");
    assert_eq!(text, "the API and the API and the API");
    assert_eq!(terms, vec!["api", "api", "api"]);
}

// ── Multi-word terms ──────────────────────────────────────────────────
#[test]
fn a_name_split_into_two_words_is_rejoined() {
    let e = engine(vec![entry(1, "nextjs", "Next.js")]);
    let (text, terms) = e.apply_to_text("we built it on next js today");
    assert_eq!(text, "we built it on Next.js today");
    assert_eq!(terms, vec!["nextjs"]);
}

#[test]
fn a_name_split_into_three_words_is_rejoined() {
    let e = engine(vec![entry(1, "pineconedb", "PineconeDB")]);
    let (text, _) = e.apply_to_text("store it in pine cone db");
    assert_eq!(text, "store it in PineconeDB");
}

#[test]
fn a_term_typed_with_capitals_or_spaces_still_matches() {
    let e = engine(vec![entry(1, "Next JS", "Next.js")]);
    let (text, terms) = e.apply_to_text("next js");
    assert_eq!(text, "Next.js");
    assert_eq!(terms, vec!["Next JS"]);
}

#[test]
fn surrounding_punctuation_is_kept_around_a_joined_term() {
    let e = engine(vec![entry(1, "nextjs", "Next.js")]);
    let (text, _) = e.apply_to_text("(next js).");
    assert_eq!(text, "(Next.js).");
}

#[test]
fn words_are_not_joined_across_punctuation_or_lines() {
    let e = engine(vec![entry(1, "nextjs", "Next.js")]);
    assert_eq!(e.apply_to_text("next, js").0, "next, js");
    assert_eq!(e.apply_to_text("next\njs").0, "next\njs");
}

#[test]
fn a_run_that_only_sounds_like_a_term_is_left_alone() {
    // "to ray" sounds like "tauri", but it is someone talking to Ray.
    let e = engine(vec![entry(1, "tauri", "Tauri")]);
    assert_eq!(e.apply_to_text("talk to ray").0, "talk to ray");
}

#[test]
fn a_near_miss_run_never_swallows_a_word() {
    // "dockerhi" is close to "docker"; joining would delete "hi".
    let e = engine(vec![entry(1, "docker", "Docker")]);
    let (text, terms) = e.apply_to_text("docker hi");
    assert_eq!(text, "Docker hi");
    assert_eq!(terms, vec!["docker"]);
}

// ── Running text ──────────────────────────────────────────────────────
#[test]
fn non_english_text_never_panics() {
    // The sound-alike encoder slices bytes; it must never see other scripts.
    let e = engine(vec![entry(1, "nexus", "Nexus"), entry(2, "café", "Café")]);
    let (text, _) = e.apply_to_text("naïve café über 日本語 Привет 🚀 cafés");
    assert_eq!(text, "naïve Café über 日本語 Привет 🚀 Cafés");
}

#[test]
fn a_possessive_keeps_its_ending() {
    let e = engine(vec![entry(1, "docker", "Docker")]);
    assert_eq!(e.apply_to_text("docker's daemon").0, "Docker's daemon");
    assert_eq!(e.apply_to_text("dokker’s daemon").0, "Docker’s daemon");

    let e = engine(vec![
        entry(1, "levi", "Levi's"),
        entry(2, "balaam's", "Balaam's"),
    ]);
    assert_eq!(
        e.apply_to_text("levi's and balaam's").0,
        "Levi's and Balaam's"
    );
}

#[test]
fn a_plural_keeps_its_s_but_a_misspelling_is_not_a_plural() {
    let e = engine(vec![
        entry(1, "docker", "Docker"),
        entry(2, "postgres", "PostgreSQL"),
    ]);
    assert_eq!(e.apply_to_text("two dockers").0, "two Dockers");
    assert_eq!(e.apply_to_text("postgress is down").0, "PostgreSQL is down");
}

#[test]
fn a_short_word_is_not_matched_by_sound_alone() {
    let e = engine(vec![entry(1, "tauri", "Tauri")]);
    assert_eq!(e.apply_to_text("the tory party").0, "the tory party");
}
