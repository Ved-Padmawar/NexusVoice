use super::*;

use crate::models::catalog;

#[test]
fn every_catalog_language_has_a_name() {
    // A code without a name shows up raw in the picker and can't be searched.
    for model in catalog::all() {
        for code in &model.languages {
            assert!(
                catalog::language_name(primary_of(code)).is_some(),
                "{}: no language_names entry for {code}",
                model.id
            );
        }
    }
}

#[test]
fn every_model_lists_its_languages() {
    // An empty list would offer nothing but auto-detect in the picker.
    for model in catalog::all() {
        assert!(!model.languages.is_empty(), "{}: no languages", model.id);
    }
}

#[test]
fn a_model_covers_the_sentinels_and_what_it_offers_but_nothing_else() {
    let model = &catalog::all()[0];
    let offered = &model.languages[0];
    assert!(model_covers(model, AUTO));
    assert!(model_covers(model, DEFAULT));
    assert!(model_covers(model, offered));
    assert!(model_covers(model, primary_of(offered)));
    assert!(!model_covers(model, "zz"));
}

#[test]
fn unset_resolves_to_the_default_not_auto_detect() {
    // Auto-detect must be an explicit choice: it is what mixes languages
    // mid-sentence on the streaming path.
    assert_eq!(resolve(None), Some(DEFAULT));
}

#[test]
fn auto_sentinel_resolves_to_no_hint() {
    assert_eq!(resolve(Some(AUTO)), None);
}

#[test]
fn a_code_passes_through_unchanged() {
    // The engine validates against the model, so resolve must not rewrite codes.
    assert_eq!(resolve(Some("ja")), Some("ja"));
    assert_eq!(resolve(Some("en-GB")), Some("en-GB"));
}

#[test]
fn the_exact_code_is_preferred_when_offered() {
    assert_eq!(offered_for(&["en-GB", "en", "en-US"], "en"), Some("en"));
}

#[test]
fn the_default_falls_back_to_us_english_then_to_any_locale() {
    assert_eq!(offered_for(&["en-GB", "en-US"], DEFAULT), Some("en-US"));
    assert_eq!(offered_for(&["en-AU", "en-GB"], DEFAULT), Some("en-AU"));
    assert_eq!(offered_for(&["de-AT", "de-DE"], "de"), Some("de-AT"));
    assert_eq!(offered_for(&["de", "fr"], DEFAULT), None);
}

#[test]
fn a_locale_is_named_by_its_primary_subtag() {
    assert_eq!(display_name("de-DE", false), "German");
    assert_eq!(display_name("en-GB", true), "English (GB)");
    assert_eq!(display_name("te", false), "Telugu");
    assert_eq!(display_name("yue", false), "Cantonese");
    assert_eq!(primary_of("de-DE"), "de");
    assert_eq!(primary_of("de"), "de");
}

#[test]
fn a_language_is_matched_under_another_models_code_for_it() {
    // Whisper calls Norwegian `no`, Nemotron `nb-NO`: one language, so a
    // choice made with one must not reset or fall back on the other.
    let whisper = catalog::find("whisper-small").unwrap();
    assert!(model_covers(whisper, "nb"));
    assert_eq!(offered_for(&["no", "en"], "nb"), Some("no"));
    assert_eq!(identity("nb-NO"), identity("no"));
}
