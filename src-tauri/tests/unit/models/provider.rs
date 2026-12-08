//! Model selection: benchmark recommendation and override resolution.

use super::*;

#[test]
fn legacy_size_keywords_map_to_catalog_ids() {
    assert_eq!(canonical_override("tiny"), Some("whisper-tiny"));
    assert_eq!(canonical_override("large"), Some("whisper-large-turbo"));
    assert_eq!(canonical_override("large-full"), Some("whisper-large"));
}

#[test]
fn canonical_override_accepts_current_ids_and_trims() {
    assert_eq!(canonical_override("whisper-medium"), Some("whisper-medium"));
    assert_eq!(
        canonical_override("  whisper-medium\n"),
        Some("whisper-medium")
    );
}

#[test]
fn canonical_override_rejects_unknown() {
    assert_eq!(canonical_override("bogus"), None);
    assert_eq!(canonical_override(""), None);
}

#[test]
fn every_legacy_keyword_maps_to_a_real_model() {
    for (legacy, id) in LEGACY_OVERRIDES {
        assert!(
            catalog::find(id).is_some(),
            "legacy '{legacy}' maps to missing model '{id}'"
        );
    }
}

fn every_language() -> Vec<&'static str> {
    let mut codes: Vec<&str> = catalog::all()
        .iter()
        .flat_map(|m| m.languages.iter().map(String::as_str))
        .collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

fn picks_of(picks: Picks) -> [&'static ModelEntry; 3] {
    [picks.best, picks.fast, picks.accurate]
}

#[test]
fn every_pick_speaks_the_saved_language() {
    for code in every_language() {
        for on_gpu in [true, false] {
            for m in picks_of(recommend(Some(code), on_gpu)) {
                assert!(
                    m.languages
                        .iter()
                        .any(|l| language::identity(l) == language::identity(code)),
                    "{} recommended for '{code}', which it does not speak",
                    m.id
                );
            }
        }
    }
}

#[test]
fn the_accurate_pick_is_never_less_accurate_than_the_best_pick() {
    for code in every_language() {
        let wanted = language::identity(code);
        for on_gpu in [true, false] {
            let picks = recommend(Some(code), on_gpu);
            let error = |m: &ModelEntry| {
                m.benchmark
                    .errors
                    .iter()
                    .find(|(c, _)| language::identity(c) == wanted)
                    .map(|(_, e)| *e)
            };
            if let (Some(best), Some(accurate)) = (error(picks.best), error(picks.accurate)) {
                assert!(
                    accurate <= best,
                    "'{code}': {} beats {}",
                    picks.best.id,
                    picks.accurate.id
                );
            }
        }
    }
}

#[test]
fn auto_detect_recommends_only_multilingual_models() {
    for on_gpu in [true, false] {
        for m in picks_of(recommend(Some(language::AUTO), on_gpu)) {
            assert!(m.multilingual, "{} is English-only", m.id);
        }
    }
}
