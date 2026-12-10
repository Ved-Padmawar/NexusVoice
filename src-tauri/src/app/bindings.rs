use crate::bridge::{commands, events};

/// The command and event registry, and the single source of the generated TS
/// bindings. Adding one here is what puts it in `src/shared/bindings.ts`.
pub fn command_bindings() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .error_handling(tauri_specta::ErrorHandlingMode::Throw)
        .commands(tauri_specta::collect_commands![
            commands::subscribe,
            commands::list_input_devices,
            commands::set_input_device,
            commands::set_keep_mic_open,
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
            commands::start_model_download,
            commands::cancel_model_download,
            commands::set_model_override,
            commands::set_language,
            commands::set_setup_language,
            commands::get_languages,
            commands::set_model_unload,
            commands::get_hardware_profile,
            commands::get_model_catalog,
            commands::get_diarizer_catalog,
            commands::rescan_models,
            commands::delete_model,
            commands::start_cuda_download,
            commands::cancel_cuda_download,
            commands::remove_cuda_pack,
            commands::set_format_enabled,
            commands::save_format_endpoint,
            commands::test_format_connection,
            commands::open_logs_folder,
            commands::resize_pill,
            commands::set_pill_hitbox,
            commands::log_frontend,
            commands::wait_for_app_ready,
            commands::prepare_restart,
            commands::cancel_restart,
            commands::relaunch_app,
            commands::set_saved_audio,
            commands::retry_saved_audio_cleanup,
            commands::clear_saved_audio,
            commands::set_transcript_pinned,
            commands::restore_transcript,
            commands::inspect_audio_file,
            commands::cancel_job,
            commands::retranscribe_transcript,
            commands::import_audio_file,
            commands::set_theme,
            commands::set_meeting_diarizer,
            commands::set_meeting_system_audio,
            commands::set_meeting_summary,
            commands::set_meeting_keep_audio,
            commands::start_meeting,
            commands::stop_meeting,
            commands::discard_meeting,
            commands::import_meeting,
            commands::cancel_meeting_processing,
            commands::retry_meeting,
            commands::list_meetings,
            commands::get_meeting,
            commands::rename_meeting,
            commands::rename_speaker,
            commands::delete_meeting,
            commands::open_meetings_window,
            commands::export_meeting,
            commands::show_meeting_audio,
        ])
        .events(tauri_specta::collect_events![
            events::TranscriptionPartial,
            events::TranscriptionPartialEnd,
            events::TranscriptionComplete,
            events::TranscriptionError,
            events::TranscriptionWarning,
            events::PillWaveform,
            events::ModelDownloadCancelled,
            events::LanguageReset,
            events::CudaDownloadComplete,
            events::CudaDownloadError,
            events::JobFinished,
        ])
}

/// Write `src/shared/bindings.ts`; debug launches and the test suite both regenerate it.
#[cfg(any(debug_assertions, test))]
pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>) {
    let generated = builder
        .export_str(
            specta_typescript::Typescript::default()
                .bigint(specta_typescript::BigIntExportBehavior::Number),
        )
        .expect("failed to export typescript bindings");
    let mut normalized = String::with_capacity(generated.len());
    for line in generated.lines() {
        normalized.push_str(line.trim_end());
        normalized.push('\n');
    }
    std::fs::write("../src/shared/bindings.ts", normalized)
        .expect("failed to write typescript bindings");
}

#[cfg(test)]
#[path = "../../tests/unit/app/bindings.rs"]
mod tests;
