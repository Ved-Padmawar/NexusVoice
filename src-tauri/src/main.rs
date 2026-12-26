#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod bridge;
mod cli;
mod data;
mod engine;
mod host;
mod jobs;
mod mirror;
mod models;
mod platform;
mod recordings;
mod server;
mod session;
mod settings;
mod sync;
mod text;
mod turns;

fn main() {
    // Before Tauri and single-instance handling: a worker is not the app.
    if engine::is_worker_invocation() {
        std::process::exit(engine::run_worker());
    }
    let context = tauri::generate_context!();
    if let Some(code) = cli::run(&context.config().identifier) {
        std::process::exit(code);
    }
    engine::record_launched_exe();
    app::run(context);
}
