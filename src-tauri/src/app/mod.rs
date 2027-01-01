//! Startup: logging, plugins, and wiring each owner into Tauri's managed state.

mod bindings;

use tauri::Manager;

use crate::cli;
use crate::data::Database;
use crate::host::Host;
use crate::jobs::Jobs;
use crate::models::{cache::EngineCache, cuda::CudaPack, library::ModelLibrary};
use crate::platform::{hardware, hotkeys::Hotkeys, main_window, pill, remote, tray};
use crate::recordings::Recordings;
use crate::server::Server;
use crate::session::{Learner, Recorder};
use crate::settings::{Secrets, Settings};
use crate::text::cleanup::Cleanup;
use crate::text::dictionary::Dictionary;
use crate::turns::Turns;

const LOG_MAX_SIZE: u128 = 10 * 1024 * 1024;

/// Models live in the release data dir even in dev, so a dev build reuses
/// downloads. Everything else stays per-identifier. Dev's dir is the release
/// one plus a `.dev` suffix.
fn shared_models_dir(app_data_dir: &std::path::Path) -> std::path::PathBuf {
    let shared_root = app_data_dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".dev"))
        .map_or_else(
            || app_data_dir.to_path_buf(),
            |release| app_data_dir.with_file_name(release),
        );
    shared_root.join("models")
}

/// A short id for this run, on every log line, so interleaved runs can be told apart.
fn session_id() -> &'static str {
    use std::sync::OnceLock;
    static SESSION_ID: OnceLock<String> = OnceLock::new();
    SESSION_ID.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        #[allow(clippy::cast_possible_truncation)] // low 32 bits are all we want for an id
        let low = (nanos & 0xffff_ffff) as u64;
        format!("{low:08x}")
    })
}

fn log_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    let file = tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
        file_name: Some("nexusvoice".into()),
    });
    #[cfg(debug_assertions)]
    let targets = vec![
        tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
        tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Webview),
        file,
    ];
    #[cfg(not(debug_assertions))]
    let targets = vec![file];

    tauri_plugin_log::Builder::new()
        .targets(targets)
        .level(log::LevelFilter::Info)
        // D-Bus on Linux logs each step, credentials included, and warns of nothing.
        .level_for("zbus", log::LevelFilter::Error)
        .level_for("tracing", log::LevelFilter::Warn)
        .max_file_size(LOG_MAX_SIZE)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
        // One JSON object per line, so logs are queryable.
        .format(|out, message, record| {
            let line = serde_json::json!({
                "ts": chrono::Utc::now().to_rfc3339(),
                "level": record.level().as_str(),
                "target": record.target(),
                "session": session_id(),
                "msg": message.to_string(),
            });
            out.finish(format_args!("{line}"));
        })
        .build()
}

pub fn run(context: tauri::Context) {
    // Wayland lets no window place itself or stay on top, which the pill must.
    // Xwayland does; without it GTK takes the next in the list.
    #[cfg(target_os = "linux")]
    if std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11,wayland");
    }

    // Debug only: log panics before the default hook prints them.
    #[cfg(debug_assertions)]
    {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log::error!("PANIC: {info}");
            default_hook(info);
        }));
    }

    let specta_builder = bindings::command_bindings();

    // Debug only: regenerate the TS bindings. Release builds ship the committed file.
    #[cfg(debug_assertions)]
    bindings::export_bindings(&specta_builder);

    let builder = tauri::Builder::default().on_window_event(main_window::on_window_event);
    #[cfg(windows)]
    let builder = builder.on_window_event(pill::window::on_window_event);
    builder
        // A second launch is either a flag (a dictation one on Wayland, where
        // the desktop owns the shortcut) or the user reopening the window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !remote::handle_args(app, &args) {
                main_window::show(app);
            }
        }))
        .plugin(log_plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(specta_builder.invoke_handler())
        .setup(move |app| {
            specta_builder.mount_events(app)?;
            setup(app)?;
            tray::build(app)?;
            pill::window::spawn_create(app.handle().clone());
            #[cfg(windows)]
            pill::window::spawn_keep_on_top(app.handle().clone());
            Ok(())
        })
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                app.state::<Recorder>().shutdown();
            }
        });
}

/// Manage every owner and start the background work they need.
fn setup(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let app_data_dir = app.path().app_data_dir().map_err(std::io::Error::other)?;
    std::fs::create_dir_all(&app_data_dir)?;
    let cuda_damaged = crate::models::cuda::prepare(&app_data_dir);

    let models_dir = shared_models_dir(&app_data_dir);
    std::fs::create_dir_all(&models_dir)?;
    // Nothing downloads yet, so any .part file is debris.
    crate::models::downloader::clean_stale_parts(&models_dir);

    // The database opens in the background; only the settings file is read here.
    let secrets = Secrets::new(app.config().identifier.clone());
    let library = ModelLibrary::new(models_dir.clone());
    app.manage(Settings::load(
        &app_data_dir,
        secrets,
        library.ids_on_disk(),
    ));
    app.manage(library);
    reset_input_device_saved_by_name(&app.state::<Settings>());
    app.manage(Database::default());
    app.manage(Dictionary::new());
    app.manage(Cleanup::new(&models_dir));
    Cleanup::follow_setting(app.handle());
    app.manage(EngineCache::new(models_dir, app_data_dir.clone()));
    app.manage(CudaPack::new(app_data_dir.clone(), cuda_damaged));
    CudaPack::check_at_start(app.handle());
    app.manage(Turns::new());
    app.manage(Server::new());
    app.manage(Host::new());
    app.manage(Recorder::new());
    app.manage(Learner::default());
    app.state::<Recorder>()
        .set_mic_when_idle(app.state::<Settings>().mic_when_idle());
    // macOS would ask for the microphone before it is needed.
    if cfg!(windows) {
        app.state::<Recorder>().ready_mic(&app.state::<Settings>());
    }
    Recorder::follow_engine(app.handle());
    app.manage(Hotkeys::new());
    Hotkeys::listen(app.handle());
    app.manage(Recordings::open(app_data_dir.join("recordings")));
    app.manage(Jobs::new());

    spawn_open_database(app.handle().clone(), app_data_dir.join("nexusvoice.db"));
    spawn_log_hardware();

    let app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        app_handle
            .state::<Hotkeys>()
            .restore(&app_handle, &app_handle.state::<Settings>())
            .await;
    });

    // Wayland refuses global shortcuts, so dictation is also reachable by signal.
    #[cfg(target_os = "linux")]
    remote::listen_for_signals(app.handle().clone());

    // Now, so the first transcription is instant; recording start retries.
    Server::follow_settings(app.handle());
    Host::follow_settings(app.handle());
    cli::answer::listen(app.handle());
    crate::models::idle::spawn_watcher(app.handle().clone());
    Ok(())
}

/// A microphone saved by name in an older version falls back to the default.
fn reset_input_device_saved_by_name(settings: &Settings) {
    if settings
        .input_device()
        .is_some_and(|saved| !crate::audio::is_device_id(&saved))
    {
        if let Err(e) = settings.set_input_device(None) {
            log::error!("could not reset the saved microphone: {e}");
        }
    }
}

fn spawn_open_database(app: tauri::AppHandle, db_path: std::path::PathBuf) {
    tauri::async_runtime::spawn(async move {
        // May run migrations; this is the slow part.
        let result = crate::data::connection::open_database(&db_path).await;
        // Before the pool is published: a dictation waiting on it would
        // otherwise be corrected against an empty dictionary.
        if let Ok(pool) = &result {
            if let Err(e) = app.state::<Dictionary>().load(pool).await {
                log::error!("could not load the dictionary: {e}");
            }
        }
        // Publish either outcome, so waiting commands are released.
        app.state::<Database>().set(result.clone());
        if let Err(e) = result {
            log::error!("database init failed: {e}");
            return;
        }
        log::info!("database ready");
        if let Err(e) = crate::recordings::reconcile(&app).await {
            log::warn!("could not reconcile the saved audio: {e}");
        }
        if let Err(e) = crate::recordings::apply_limit(&app).await {
            log::warn!("could not apply the saved audio limit on startup: {e}");
        }
        if let Err(e) = crate::jobs::resume(&app).await {
            log::warn!("could not resume the interrupted imports: {e}");
        }
    });
}

/// Hardware detection makes blocking syscalls, so it must not run on the main thread.
fn spawn_log_hardware() {
    tauri::async_runtime::spawn(async move {
        let hw = tokio::task::spawn_blocking(|| hardware::cached_profile().clone())
            .await
            .unwrap_or_default();

        log::info!("NexusVoice v{} starting", env!("CARGO_PKG_VERSION"));
        log::info!("OS: {}", std::env::consts::OS);
        log::info!("RAM: {:.1} GB", hw.ram_gb);
        log::info!(
            "GPU: {} ({}, {:.1} GB VRAM)",
            hw.gpu_name.as_deref().unwrap_or("none"),
            hw.execution_provider,
            hw.vram_gb
        );
    });
}
