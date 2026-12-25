//! Self-hosted transcription server: runs the app's speech engine on another
//! machine and serves it over a WebSocket (see `protocol`).

mod config;
mod dictation;
mod engine;
mod gpu;
mod library;
mod models;
mod protocol;
mod settings;
mod socket;
mod sync;

use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;

use axum::serve::ListenerExt;
use clap::Parser;
use tokio::net::TcpListener;

use config::Config;
use library::Library;
use settings::Settings;

fn main() -> io::Result<()> {
    // Before argument parsing: a worker is not the server.
    if engine::is_worker_invocation() {
        std::process::exit(engine::run_worker());
    }
    engine::record_launched_exe();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    serve(&Config::parse())
}

#[tokio::main]
async fn serve(config: &Config) -> io::Result<()> {
    let data_dir = config.data_dir()?;
    let settings = Settings::open(&data_dir)?;
    // Bound first, so a taken port fails before any long download.
    let listener = TcpListener::bind(config.bind).await?;
    gpu::prepare(&data_dir, config.no_cuda).await;

    let api_key = settings.api_key().to_string();
    let library = Library::open(data_dir, settings)?;
    library.load_selected();

    announce(listener.local_addr()?, &api_key);
    let listener = listener.tap_io(|stream| {
        // Partials and packets are small: waiting to batch them only adds lag.
        if let Err(e) = stream.set_nodelay(true) {
            log::warn!("could not set TCP_NODELAY: {e}");
        }
    });
    axum::serve(listener, socket::router(Arc::from(api_key), library)).await
}

/// What the user types into the app.
fn announce(bound: SocketAddr, api_key: &str) {
    let ip = if bound.ip().is_unspecified() {
        local_ip().unwrap_or(bound.ip())
    } else {
        bound.ip()
    };
    println!("\nNexusVoice server {}", env!("CARGO_PKG_VERSION"));
    println!("  URL      http://{}", SocketAddr::new(ip, bound.port()));
    println!("  API key  {api_key}\n");
}

/// This machine's address on its main network. Connecting a UDP socket only
/// picks a route; nothing is sent.
fn local_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}
