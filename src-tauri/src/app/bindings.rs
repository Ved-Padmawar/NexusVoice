use crate::bridge::commands;
use crate::jobs;
use crate::models::{cuda, language, library};
use crate::session::events;

/// The command and event registry, and the single source of the generated TS
/// bindings. Adding one here is what puts it in `src/shared/bindings.ts`, so
/// the frontend never spells a name or payload by hand.
///
/// State reaches the windows one way: through its owner's `Store`, pushed by
/// the `mirror`. Events, each declared beside its owner, are streams (the live
/// transcript, the waveform) and notices of something that happened, for a
/// toast or a one-off reaction. Neither carries state a window keeps.
pub fn command_bindings() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .error_handling(tauri_specta::ErrorHandlingMode::Throw)
        // Ids, counts and byte sizes stay far below 2^53, so `number` holds them exactly.
        .dangerously_cast_bigints_to_number()
        .commands(tauri_specta::collect_commands![
            commands::subscribe,
            commands::list_input_devices,
            commands::set_input_device,
            commands::set_mic_when_idle,
            commands::pause_dictation,
            commands::resume_dictation,
            commands::commit_dictation,
            commands::get_usage_stats,
            commands::get_daily_words,
            commands::get_history_apps,
            commands::get_transcripts,
            commands::search_transcripts,
            commands::delete_transcript,
            commands::update_dictionary,
            commands::delete_dictionary_entry,
            commands::export_transcripts,
            commands::reveal_in_folder,
            commands::get_injection_status,
            commands::set_paste_mode,
            commands::set_hotkey,
            commands::suspend_hotkeys,
            commands::resume_hotkeys,
            commands::set_pill_setting,
            commands::set_clean_speech,
            commands::set_learn_words,
            commands::delete_cleanup_model,
            commands::start_model_download,
            commands::cancel_model_download,
            commands::set_model_override,
            commands::set_language,
            commands::set_setup_language,
            commands::get_languages,
            commands::set_model_unload,
            commands::get_hardware_profile,
            commands::get_model_catalog,
            commands::rescan_models,
            commands::delete_model,
            commands::start_cuda_download,
            commands::cancel_cuda_download,
            commands::remove_cuda_pack,
            commands::save_server,
            commands::remove_server,
            commands::use_server,
            commands::set_sharing,
            commands::set_key_required,
            commands::renew_host_key,
            commands::set_format_enabled,
            commands::save_format_endpoint,
            commands::test_format_connection,
            commands::open_logs_folder,
            commands::set_pill_hitbox,
            commands::log_frontend,
            commands::copy_secret,
            commands::wait_for_app_ready,
            commands::reveal_main_window,
            commands::prepare_restart,
            commands::cancel_restart,
            commands::relaunch_app,
            commands::set_saved_audio,
            commands::retry_saved_audio_cleanup,
            commands::clear_saved_audio,
            commands::set_transcript_pinned,
            commands::restore_transcript,
            commands::pick_audio_file,
            commands::inspect_audio_file,
            commands::cancel_job,
            commands::retranscribe_transcript,
            commands::import_audio_file,
        ])
        .events(tauri_specta::collect_events![
            events::TranscriptionPartial,
            events::TranscriptionPartialEnd,
            events::TranscriptionComplete,
            events::TranscriptionError,
            events::TranscriptionWarning,
            events::WordsLearned,
            events::PillWaveform,
            library::ModelDownloadCancelled,
            language::LanguageReset,
            cuda::CudaDownloadComplete,
            cuda::CudaDownloadError,
            jobs::JobFinished,
        ])
}

/// Write `src/shared/bindings.ts`; debug launches and the test suite both regenerate it.
#[cfg(any(debug_assertions, test))]
pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>) {
    const PATH: &str = "../src/shared/bindings.ts";
    builder
        .export(specta_typescript::Typescript::default(), PATH)
        .expect("failed to export typescript bindings");
    // The generator leaves trailing spaces after each `|` of a multi-line union.
    let generated = std::fs::read_to_string(PATH).expect("failed to read typescript bindings");
    let mut trimmed = String::with_capacity(generated.len());
    for line in generated.lines() {
        trimmed.push_str(line.trim_end());
        trimmed.push('\n');
    }
    std::fs::write(PATH, trimmed).expect("failed to write typescript bindings");
}

#[cfg(test)]
#[path = "../../tests/unit/app/bindings.rs"]
mod tests;
