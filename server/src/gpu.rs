//! Getting CUDA ready before the first model loads. Without it the engine picks
//! Vulkan, if built in, or the CPU.

use std::path::{Path, PathBuf};

use crate::models::cuda::{self, PackState, Progress};
use crate::models::downloader::DownloadError;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

/// How far a download moves between log lines.
const LOG_EVERY_PERCENT: u8 = 10;

/// Download and install the CUDA pack if this machine can use it. No failure
/// here stops the server.
pub async fn prepare(data_dir: &Path, disabled: bool) {
    if disabled {
        if let Err(e) = cuda::remove(data_dir) {
            log::warn!("could not remove the CUDA pack: {e}");
        }
        return;
    }
    let dir = data_dir.to_path_buf();
    if !spawn_blocking(move || needs_download(&dir))
        .await
        .expect("CUDA check panicked")
    {
        return;
    }
    log::info!("downloading CUDA support for this GPU (once per engine version)");
    match download(data_dir).await {
        Ok(()) => log::info!("CUDA support installed"),
        Err(DownloadError::Failed(message)) => {
            log::warn!("continuing without CUDA: {message}");
        }
        // Nothing cancels it.
        Err(DownloadError::Cancelled) => {}
    }
}

/// Reads the driver and hashes the pack, so it runs off the runtime.
fn needs_download(data_dir: &Path) -> bool {
    let damaged = cuda::install_staged(data_dir);
    cuda::supported() && (damaged || cuda::pack_state(data_dir) != PackState::Installed)
}

async fn download(data_dir: &Path) -> Result<(), DownloadError> {
    let mut logged = 0;
    cuda::download(
        data_dir,
        &CancellationToken::new(),
        |progress| match progress {
            Progress::Downloading(percent) if percent >= logged + LOG_EVERY_PERCENT => {
                logged = percent;
                log::info!("CUDA download: {percent}%");
            }
            Progress::Downloading(_) => {}
            Progress::Verifying => log::info!("unpacking and checking CUDA"),
        },
    )
    .await?;
    let dir: PathBuf = data_dir.to_path_buf();
    // No worker runs yet, so nothing holds the old pack.
    let damaged = spawn_blocking(move || cuda::install_staged(&dir))
        .await
        .expect("CUDA install panicked");
    if damaged || cuda::pack_state(data_dir) != PackState::Installed {
        return Err("the downloaded pack could not be installed"
            .to_string()
            .into());
    }
    Ok(())
}
