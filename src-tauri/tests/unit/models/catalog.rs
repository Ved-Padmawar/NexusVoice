//! Catalog integrity: the JSON is compiled in, so these guard authoring errors.

use super::*;

#[test]
fn catalog_parses_and_is_non_empty() {
    assert!(!all().is_empty());
}

#[test]
fn ids_are_unique() {
    let mut ids: Vec<&str> = all().iter().map(|m| m.id.as_str()).collect();
    ids.sort_unstable();
    let count = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), count, "duplicate model id in models.json");
}

#[test]
fn filenames_are_unique() {
    // Two entries sharing a filename would collide on disk and in delete//list.
    let mut names: Vec<&str> = all().iter().map(|m| m.filename.as_str()).collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count, "duplicate filename in models.json");
}

#[test]
fn entries_are_sorted_by_tier() {
    assert!(all().windows(2).all(|w| w[0].tier <= w[1].tier));
}

#[test]
fn every_entry_is_well_formed() {
    for m in all() {
        assert!(!m.id.is_empty(), "empty id");
        assert!(!m.display_name.is_empty(), "{}: empty display_name", m.id);
        assert!(!m.pipelines.is_empty(), "{}: no pipelines", m.id);
        assert!(
            m.pipelines.contains(&m.default_pipeline),
            "{}: default_pipeline not in pipelines",
            m.id
        );
        assert!(m.size_bytes > 0, "{}: size_bytes must be set", m.id);
        assert!(m.url.starts_with("https://"), "{}: url must be https", m.id);
        assert!(
            m.url.ends_with(&m.filename),
            "{}: url must end with filename ({})",
            m.id,
            m.filename
        );
    }
}

#[test]
fn urls_point_at_gguf_files() {
    // transcribe.cpp loads GGUF; the legacy ggml `.bin` files fail at load time.
    for m in all() {
        assert!(
            std::path::Path::new(&m.filename)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gguf")),
            "{} is not a GGUF file ({})",
            m.id,
            m.filename
        );
    }
}

#[test]
fn find_resolves_known_and_rejects_unknown() {
    let first = &all()[0];
    assert_eq!(
        find(&first.id).map(|m| m.id.as_str()),
        Some(first.id.as_str())
    );
    assert!(find("no-such-model").is_none());
}

#[test]
fn catalog_offers_both_pipelines() {
    // The two-path design needs at least one model on each side.
    let has = |p: Pipeline| all().iter().any(|m| m.pipelines.contains(&p));
    assert!(has(Pipeline::SingleShot));
    assert!(has(Pipeline::Streaming));
}

#[test]
fn dual_pipeline_models_default_to_streaming() {
    // A model that can stream should, since that is the lower-latency path.
    for m in all().iter().filter(|m| m.pipelines.len() > 1) {
        assert_eq!(m.default_pipeline, Pipeline::Streaming, "{}", m.id);
    }
}

#[test]
fn part_file_paths_cannot_collide() {
    // The downloader derives its resume file as `filename.with_extension("part")`.
    // Two models whose names differ only by extension would share one `.part`
    // and corrupt each other's resumed transfer.
    let mut parts: Vec<String> = all()
        .iter()
        .map(|m| {
            std::path::Path::new(&m.filename)
                .with_extension("part")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let total = parts.len();
    parts.sort_unstable();
    parts.dedup();
    assert_eq!(parts.len(), total, "two models would share a .part file");
}

#[test]
fn no_filename_contains_a_path_separator() {
    // `models_dir.join(filename)` must stay inside the models directory.
    for m in all() {
        assert!(
            !m.filename.contains('/') && !m.filename.contains('\\'),
            "{}: filename must be a bare file name ({})",
            m.id,
            m.filename
        );
        assert!(!m.filename.contains(".."), "{}: path traversal", m.id);
    }
}

#[test]
fn benchmarks_measure_only_languages_the_model_speaks() {
    // An error keyed by the wrong code is never looked up: the model silently
    // drops out of the recommendation for that language.
    for m in all() {
        assert!(
            m.benchmark.gpu_xrt > 0.0 && m.benchmark.cpu_xrt > 0.0,
            "{}: no speed",
            m.id
        );
        for code in m.benchmark.errors.keys() {
            assert!(
                m.languages
                    .iter()
                    .any(|l| crate::models::language::primary_of(l) == code),
                "{}: benchmark for '{code}', a language it does not list",
                m.id
            );
        }
    }
}

#[test]
fn english_only_models_are_not_flagged_multilingual() {
    // `run_options` pins a non-multilingual model to English and passes the
    // user's language through for the rest. Flagging an English-only build as
    // multilingual sends it a code it rejects — failing every decode, not just
    // degrading quality. The filename is the ground truth here.
    for m in all() {
        let name = m.filename.to_lowercase();
        let english_only = name.contains(".en-") || name.contains("-en-");
        if english_only {
            assert!(
                !m.multilingual,
                "{} is an English-only build ({}) but is flagged multilingual",
                m.id, m.filename
            );
        }
    }
}

#[test]
fn diarizers_are_well_formed_and_never_collide_with_speech_models() {
    assert!(!diarizers().is_empty());
    for d in diarizers() {
        assert!(d.size_bytes > 0 && d.max_speakers > 0, "{}", d.id);
        assert!(d.url.starts_with("https://") && d.url.ends_with(&d.filename));
        assert!(
            std::path::Path::new(&d.filename)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gguf")),
            "{} is not a GGUF file",
            d.id
        );
        assert!(
            !d.filename.contains(['/', '\\']),
            "{}: not a bare name",
            d.id
        );
        // A shared id or file would make a download, delete or load hit the wrong model.
        assert!(find(&d.id).is_none(), "{} is also a speech model", d.id);
        assert!(all().iter().all(|m| m.filename != d.filename));
        assert_eq!(diarizers().iter().filter(|o| o.id == d.id).count(), 1);
    }
    assert_eq!(
        find_diarizer(&diarizers()[0].id).map(|d| &d.id),
        Some(&diarizers()[0].id)
    );
}
