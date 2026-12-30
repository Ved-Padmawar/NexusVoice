//! `settings.json`: what survives a restart, and the one-time import of the
//! per-setting files earlier versions wrote.

use super::*;

fn load(dir: &Path) -> Settings {
    Settings::load(dir, Secrets::mock(), Vec::new())
}

#[test]
fn a_fresh_install_starts_from_defaults_and_writes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());

    assert_eq!(settings.hotkeys(), HotkeyBindings::default());
    assert_eq!(settings.model(), None);
    assert_eq!(settings.pill(), PillSettings::default());
    assert!(dir.path().join(FILE_NAME).exists());
}

#[test]
fn a_file_from_before_newer_settings_keeps_its_choices() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "version": 1, "model": "whisper-small", "keepMicOpen": true, "server": { "saved": [
            { "id": 1, "name": "GPU", "address": "http://gpu:7870", "hasKey": false, "model": null }
        ] } }"#,
    )
    .unwrap();
    let settings = load(dir.path());

    assert_eq!(settings.model().as_deref(), Some("whisper-small"));
    assert!(settings.keep_mic_open());
    assert_eq!(settings.saved_audio(), SavedAudio::default());
    assert_eq!(settings.read(|f| f.paste_mode), PasteMode::Auto);
    assert_eq!(settings.saved_server(1).unwrap().icon, ServerIcon::Server);
}

#[test]
fn changes_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let settings = load(dir.path());
        settings
            .select_model(catalog::find("whisper-small"))
            .unwrap();
        settings.set_language(Some("fr".into())).unwrap();
        settings
            .set_model_unload(ModelUnload::After5Minutes)
            .unwrap();
    }
    let settings = load(dir.path());
    assert_eq!(settings.model().as_deref(), Some("whisper-small"));
    assert_eq!(settings.language().as_deref(), Some("fr"));
    assert_eq!(settings.model_unload(), ModelUnload::After5Minutes);
}

#[test]
fn the_microphone_is_released_when_idle_until_asked_otherwise() {
    let dir = tempfile::tempdir().unwrap();
    {
        let settings = load(dir.path());
        assert!(!settings.keep_mic_open());
        settings.set_keep_mic_open(true).unwrap();
    }
    assert!(load(dir.path()).keep_mic_open());
}

#[test]
fn turning_the_microphone_hold_back_off_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let settings = load(dir.path());
        settings.set_keep_mic_open(true).unwrap();
        settings.set_keep_mic_open(false).unwrap();
    }
    assert!(!load(dir.path()).keep_mic_open());
}

#[test]
fn a_pill_change_keeps_the_other_pill_choices() {
    // Two quick edits of different preferences must not overwrite each other.
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());

    settings
        .set_pill(PillSetting::Theme(PillTheme::Aurora))
        .unwrap();
    settings
        .set_pill(PillSetting::LiveTranscript(true))
        .unwrap();

    assert_eq!(
        load(dir.path()).pill(),
        PillSettings {
            theme: PillTheme::Aurora,
            live_transcript: true,
            ..PillSettings::default()
        }
    );
}

#[test]
fn turning_formatting_off_keeps_the_endpoint_saved_just_before() {
    // The toggle can land before the screen has read the new endpoint back.
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let draft = |provider: &str, model: &str| formatter::FormatterDraft {
        provider: provider.into(),
        profile: formatter::ProfileUpdate {
            base_url: "http://localhost:11434/v1".into(),
            model: model.into(),
            api_key: None,
        },
    };

    settings
        .save_formatter_endpoint(&draft("lmstudio", "qwen-old"))
        .unwrap();
    settings
        .save_formatter_endpoint(&draft("ollama", "qwen-new"))
        .unwrap();
    settings.set_formatter_enabled(false).unwrap();

    let saved = load(dir.path()).read(|f| f.formatter.clone());
    assert!(!saved.enabled);
    assert_eq!(saved.provider, "ollama");
    assert_eq!(saved.endpoints["ollama"].model, "qwen-new");
    assert_eq!(saved.endpoints["lmstudio"].model, "qwen-old");
}

#[test]
fn a_saved_audio_change_keeps_the_other_choice() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());

    settings
        .set_saved_audio(SavedAudioSetting::Keep(25))
        .unwrap();
    settings
        .set_saved_audio(SavedAudioSetting::Enabled(false))
        .unwrap();

    assert_eq!(
        load(dir.path()).saved_audio(),
        SavedAudio {
            enabled: false,
            keep: 25
        }
    );
}

#[test]
fn a_change_takes_a_revision_only_once_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());

    let saved = settings.set_language(Some("fr".into())).unwrap();

    // The folder is gone, so the next write fails and memory keeps "fr".
    dir.close().unwrap();
    assert!(settings.set_language(Some("de".into())).is_err());
    assert_eq!(settings.saved.committed(), saved);
    assert_eq!(settings.language().as_deref(), Some("fr"));
}

#[test]
fn an_old_formatter_file_missing_fields_still_imports() {
    // A blank key is the local-server case, and a build before per-provider
    // profiles wrote no profiles at all: absent must load, not wipe the setup.
    let write_and_load = |json: &str| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("format_config.json"), json).unwrap();
        load(dir.path()).read(|f| f.formatter.clone())
    };

    assert_eq!(write_and_load("{}"), FormatterSettings::default());
    let formatter = write_and_load(
        r#"{"enabled":true,"profiles":{"ollama":{"baseUrl":"http://localhost:11434/v1","model":"qwen"}}}"#,
    );
    assert!(formatter.enabled);
    assert_eq!(formatter.provider, "ollama");
    assert_eq!(formatter.endpoints["ollama"].model, "qwen");
}

#[test]
fn the_old_per_setting_files_are_imported_once_then_removed() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write(
        "hotkeys.json",
        r#"{"pushToTalk":"Ctrl+Space","dictationCommit":"Ctrl+Enter"}"#,
    );
    write("model_override", "parakeet\n");
    write("model_unload", r#""after10Minutes""#);
    write("language", "de");
    write("input_device", "USB Mic");
    write(
        "format_config.json",
        r#"{"enabled":true,"provider":"ollama","profiles":{"ollama":{"baseUrl":"http://localhost:11434/v1","model":"qwen","apiKey":""}}}"#,
    );

    let settings = load(dir.path());

    assert_eq!(
        settings.hotkeys().push_to_talk.as_deref(),
        Some("Ctrl+Space")
    );
    assert_eq!(settings.hotkeys().dictation, None);
    assert_eq!(
        settings.hotkeys().dictation_commit.as_deref(),
        Some("Ctrl+Enter")
    );
    assert_eq!(settings.model().as_deref(), Some("parakeet"));
    assert_eq!(settings.model_unload(), ModelUnload::After10Minutes);
    assert_eq!(settings.language().as_deref(), Some("de"));
    assert_eq!(settings.input_device().as_deref(), Some("USB Mic"));
    let formatter = settings.read(|f| f.formatter.clone());
    assert!(formatter.enabled);
    assert_eq!(formatter.endpoints["ollama"].model, "qwen");

    for name in [
        "hotkeys.json",
        "model_override",
        "model_unload",
        "language",
        "input_device",
        "format_config.json",
    ] {
        assert!(!dir.path().join(name).exists(), "{name} should be gone");
    }
}

#[test]
fn an_unreadable_file_falls_back_to_defaults() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
    // Still present: it must not be mistaken for a first run and re-imported.
    std::fs::write(dir.path().join("model_override"), "parakeet").unwrap();

    let settings = load(dir.path());
    assert_eq!(settings.model(), None);
}

#[test]
fn a_write_leaves_no_temp_file_behind() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    settings.set_input_device(Some("Mic".into())).unwrap();

    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [FILE_NAME]);
}

#[test]
fn a_failed_formatter_save_preserves_a_replaced_or_removed_key() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let mut draft = FormatterDraft {
        provider: "openai".into(),
        profile: formatter::ProfileUpdate {
            base_url: "https://example.com/v1".into(),
            model: "original-model".into(),
            api_key: Some("original-key".into()),
        },
    };
    let saved = settings.save_formatter_endpoint(&draft).unwrap();
    dir.close().unwrap();
    draft.profile.model = "different-model".into();

    for key in ["new-key", ""] {
        draft.profile.api_key = Some(key.into());
        assert!(settings.save_formatter_endpoint(&draft).is_err());
        assert_eq!(settings.saved.committed(), saved);
        let config = settings.format_config();
        assert_eq!(config.api_key, "original-key");
        assert_eq!(config.model, "original-model");
    }
}

#[test]
fn a_formatter_key_never_goes_to_another_server() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let draft = |base_url: &str, api_key: Option<&str>| FormatterDraft {
        provider: "openai".into(),
        profile: formatter::ProfileUpdate {
            base_url: base_url.into(),
            model: "model".into(),
            api_key: api_key.map(Into::into),
        },
    };
    let key_for = |base_url| settings.format_config_for(&draft(base_url, None)).api_key;
    settings
        .save_formatter_endpoint(&draft("https://example.com/v1", Some("key")))
        .unwrap();

    assert_eq!(key_for("https://example.com/v2/"), "key");
    for elsewhere in [
        "https://example.org/v1",
        "https://example.com:8443/v1",
        "http://example.com/v1",
    ] {
        assert_eq!(key_for(elsewhere), "", "{elsewhere}");
    }

    settings
        .save_formatter_endpoint(&draft("https://example.org/v1", None))
        .unwrap();
    assert_eq!(settings.format_config().api_key, "");
    assert_eq!(settings.secrets.api_key(ApiKey::Formatter("openai")), None);
}

#[test]
fn only_an_explicit_model_change_resets_an_incompatible_language() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    settings
        .select_model(catalog::find("whisper-small"))
        .unwrap();
    settings
        .set_supported_language(Some("ja".into()))
        .unwrap()
        .unwrap();
    let english_only = catalog::find("parakeet-tdt-0.6b-v2").unwrap();
    let (_, reset) = settings.select_model(Some(english_only)).unwrap();
    assert!(reset);
    assert_eq!(settings.language().as_deref(), Some(language::DEFAULT));
    assert!(settings
        .set_supported_language(Some("ja".into()))
        .unwrap()
        .is_none());
    assert_eq!(
        load(dir.path()).language().as_deref(),
        Some(language::DEFAULT)
    );
}

#[test]
fn speech_is_english_only_when_nothing_else_can_come_out() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let whisper = catalog::find("whisper-small");
    settings.select_model(whisper).unwrap();
    assert!(settings.speaks_english(), "the default language");
    for other in [language::AUTO, "ja"] {
        settings.set_language(Some(other.into())).unwrap();
        assert!(!settings.speaks_english(), "{other}");
    }
    settings
        .select_model(catalog::find("parakeet-tdt-0.6b-v2"))
        .unwrap();
    assert!(settings.speaks_english(), "a model of only English");
}

#[test]
fn a_setup_language_drops_a_model_that_cannot_speak_it() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    settings
        .select_model(catalog::find("parakeet-tdt-0.6b-v2"))
        .unwrap();
    settings.set_setup_language("ja".into()).unwrap().unwrap();
    assert!(language::model_covers(settings.active_model(), "ja"));
    assert_eq!(settings.model(), None);
}

#[test]
fn a_setup_language_no_model_speaks_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    assert!(settings.set_setup_language("xx".into()).unwrap().is_none());
    assert_eq!(settings.language(), None);
}

#[test]
fn each_server_keeps_its_own_key_until_it_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let key_in_use = || settings.server_access().and_then(|(_, key)| key);
    settings
        .save_server(
            None,
            "GPU",
            ServerIcon::Server,
            "http://gpu:7870",
            Some("secret"),
        )
        .unwrap();
    settings
        .save_server(
            None,
            "Office",
            ServerIcon::Server,
            "http://office:7870",
            None,
        )
        .unwrap();
    assert_eq!(key_in_use(), None);

    settings.use_server(Some(1)).unwrap();
    assert_eq!(key_in_use().as_deref(), Some("secret"));
    settings.remove_server(1).unwrap();
    assert!(!settings.uses_server());

    // A later server that takes the number must not inherit the key.
    settings.remove_server(2).unwrap();
    settings
        .save_server(None, "Other", ServerIcon::Server, "http://other:7870", None)
        .unwrap();
    assert_eq!(settings.secrets.api_key(ApiKey::Server(1)), None);
}

#[test]
fn devices_need_the_same_key_again_after_a_time_without() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    let key = |new: &'static str| settings.host_key(move || Ok(new.into())).unwrap();
    assert_eq!(key("first").as_deref(), Some("first"));
    settings.set_key_required(false).unwrap();
    assert_eq!(key("second"), None);
    settings.set_key_required(true).unwrap();
    assert_eq!(key("third").as_deref(), Some("first"));
}

#[test]
fn sharing_takes_transcribing_back_to_this_pc() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    settings.set_sharing(true).unwrap();
    settings
        .save_server(None, "GPU", ServerIcon::Server, "http://gpu:7870", None)
        .unwrap();
    assert!(!settings.shares());
    settings.set_sharing(true).unwrap();
    assert!(settings.shares() && !settings.uses_server());
}

#[test]
fn the_servers_model_is_active_only_while_it_transcribes() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(dir.path());
    settings
        .select_model(catalog::find("whisper-small"))
        .unwrap();
    settings.set_language(Some("fr".into())).unwrap();
    settings
        .save_server(None, "GPU", ServerIcon::Server, "http://gpu:7870", None)
        .unwrap();

    let english = Some("parakeet-unified-en-0.6b".to_string());
    assert!(settings.follow_server_model(1, english.clone()).unwrap());
    assert_eq!(Some(settings.active_model().id.clone()), english);
    assert_eq!(settings.language().as_deref(), Some(language::DEFAULT));

    // This PC's choice was deleted meanwhile: the most capable model left is
    // active, as the windows see it too, until the choice is back.
    let on_disk = |ids: &[&str]| settings.set_on_disk(ids.iter().map(|&id| id.into()).collect());
    on_disk(&["whisper-tiny", "parakeet-tdt-0.6b-v3"]);
    assert_eq!(Some(settings.active_model().id.clone()), english);
    settings.use_server(None).unwrap();
    assert_eq!(settings.active_model().id, "parakeet-tdt-0.6b-v3");
    assert!(matches!(
        settings.saved.read(Slice::patch),
        Patch::Settings(view) if view.active_model == "parakeet-tdt-0.6b-v3"
    ));
    on_disk(&["whisper-tiny", "whisper-small", "parakeet-tdt-0.6b-v3"]);
    assert_eq!(settings.active_model().id, "whisper-small");
}
