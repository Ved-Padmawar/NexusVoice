//! Optional CUDA pack (ggml-cuda module + CUDA runtime), downloaded on demand
//! for NVIDIA GPUs, loaded by the engine workers. Downloads are staged and
//! swapped in at the next start, since loaded libraries cannot be replaced.
//!
//! - `pack`: the pack on disk: its signed manifest, safe paths, unpacking and
//!   integrity checks.

mod pack;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
use self::pack::PackFile;
use self::pack::{
    archive_complete, authenticated_manifest, confined_file, files_verified, matches_engine,
    preload, read_manifest, safe_directory, stamp_pack, unpack, verify_installed, Manifest,
    MANIFEST, MAX_MANIFEST_BYTES, REMOVE_MARKER, SIGNATURE, STAMPS,
};
use crate::mirror::{Committed, Patch, Slice, Store};
use crate::models::downloader::{
    describe_io, describe_request_error, download_file, verified, DownloadError,
};
use crate::sync::lock_recovering;

const PACK_DIR: &str = "cuda";
const STAGING_DIR: &str = "cuda.next";

const RELEASES_URL: &str = "https://github.com/Ved-Padmawar/NexusVoice/releases/download";
/// The release this build shipped in; `release.yml` sets the version from the tag.
const RELEASE_TAG: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// The oldest GPU the pack has kernels for: `sm_75` (RTX 20 / GTX 16).
const MIN_COMPUTE_CAPABILITY: (i32, i32) = (7, 5);
/// The pack's runtime is CUDA 13; NVML reports it as major * 1000 + minor * 10.
const MIN_DRIVER_CUDA: i32 = 13_000;

#[cfg(target_os = "windows")]
const PLATFORM: Option<&str> = Some("windows-x86_64");
#[cfg(target_os = "linux")]
const PLATFORM: Option<&str> = Some("linux-x86_64");
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const PLATFORM: Option<&str> = None;

#[derive(Debug, Clone, Serialize, specta::Type, Event)]
pub struct CudaDownloadComplete {
    pub attempt: u64,
    pub after: Committed,
}

/// The CUDA download failed; `after` is the status revision that shows it
/// ended, so the offer reopens on a status without the download.
#[derive(Debug, Clone, Serialize, specta::Type, Event)]
pub struct CudaDownloadError {
    pub attempt: u64,
    pub message: String,
    pub after: Committed,
}

/// A platform we build the pack for, with a GPU and driver NVML says can run it.
pub fn supported() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    PLATFORM.is_some()
        && *SUPPORTED.get_or_init(|| match query_nvml() {
            Ok((capability, driver)) => {
                log::info!("NVIDIA GPU: compute {capability:?}, driver CUDA {driver}");
                meets_requirements(capability, driver)
            }
            Err(e) => {
                log::info!("CUDA unavailable: {e}");
                false
            }
        })
}

fn meets_requirements(capability: (i32, i32), driver: i32) -> bool {
    capability >= MIN_COMPUTE_CAPABILITY && driver >= MIN_DRIVER_CUDA
}

/// The best GPU compute capability and the driver's CUDA version, from NVML.
fn query_nvml() -> Result<((i32, i32), i32), String> {
    use std::ffi::c_void;

    type Init = unsafe extern "C" fn() -> i32;
    type DriverVersion = unsafe extern "C" fn(*mut i32) -> i32;
    type Count = unsafe extern "C" fn(*mut u32) -> i32;
    type Handle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type Capability = unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32;
    type Shutdown = unsafe extern "C" fn() -> i32;

    // SAFETY: NVML's documented C API; each symbol is called with its own signature.
    unsafe {
        let nvml = load_nvml()?;
        let get = |name: &str| format!("NVML lacks {name}");
        let init = nvml
            .get::<Init>(b"nvmlInit_v2")
            .map_err(|_| get("nvmlInit_v2"))?;
        let shutdown = nvml
            .get::<Shutdown>(b"nvmlShutdown")
            .map_err(|_| get("nvmlShutdown"))?;
        let driver_version = nvml
            .get::<DriverVersion>(b"nvmlSystemGetCudaDriverVersion_v2")
            .map_err(|_| get("nvmlSystemGetCudaDriverVersion_v2"))?;
        let count = nvml
            .get::<Count>(b"nvmlDeviceGetCount_v2")
            .map_err(|_| get("nvmlDeviceGetCount_v2"))?;
        let handle = nvml
            .get::<Handle>(b"nvmlDeviceGetHandleByIndex_v2")
            .map_err(|_| get("nvmlDeviceGetHandleByIndex_v2"))?;
        let capability = nvml
            .get::<Capability>(b"nvmlDeviceGetCudaComputeCapability")
            .map_err(|_| get("nvmlDeviceGetCudaComputeCapability"))?;

        if init() != 0 {
            return Err("NVML failed to initialise".to_string());
        }
        let mut driver = 0;
        let mut devices = 0;
        let mut best = None;
        if driver_version(&raw mut driver) == 0 && count(&raw mut devices) == 0 {
            for index in 0..devices {
                let mut device = std::ptr::null_mut();
                let (mut major, mut minor) = (0, 0);
                if handle(index, &raw mut device) == 0
                    && capability(device, &raw mut major, &raw mut minor) == 0
                {
                    best = best.max(Some((major, minor)));
                }
            }
        }
        shutdown();
        best.map(|capability| (capability, driver))
            .ok_or_else(|| "NVML found no NVIDIA GPU".to_string())
    }
}

/// Load NVML from where the driver installs it: System32 on current Windows
/// drivers, `NVSMI` on older ones.
fn load_nvml() -> Result<libloading::Library, String> {
    #[cfg(windows)]
    let candidates = {
        let program_files = std::env::var_os("ProgramW6432")
            .or_else(|| std::env::var_os("ProgramFiles"))
            .map_or_else(|| "C:\\Program Files".into(), std::path::PathBuf::from);
        [
            std::path::PathBuf::from("nvml.dll"),
            program_files
                .join("NVIDIA Corporation")
                .join("NVSMI")
                .join("nvml.dll"),
        ]
    };
    #[cfg(not(windows))]
    let candidates = [std::path::PathBuf::from("libnvidia-ml.so.1")];

    let mut last_error = String::new();
    for candidate in &candidates {
        // SAFETY: NVML's initialisers have no preconditions.
        match unsafe { libloading::Library::new(candidate) } {
            Ok(library) => return Ok(library),
            Err(e) => last_error = e.to_string(),
        }
    }
    Err(format!("no NVIDIA driver: {last_error}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum PackState {
    Absent,
    /// Unsigned, so never loaded: installed before verification existed.
    Unverified,
    /// Usable by this build; loaded unless the driver is missing or too old.
    Installed,
    /// Signed and current, but a library failed its integrity check at start, so
    /// it was not loaded. Downloading again repairs it.
    Damaged,
    /// Downloaded; applied at the next start.
    PendingInstall,
    /// Removed while loaded; deleted at the next start.
    PendingRemoval,
}

pub fn pack_state(app_data_dir: &Path) -> PackState {
    let dir = app_data_dir.join(PACK_DIR);
    if read_manifest(&app_data_dir.join(STAGING_DIR)).is_some_and(|m| matches_engine(&m)) {
        PackState::PendingInstall
    } else if dir.join(REMOVE_MARKER).exists() {
        PackState::PendingRemoval
    } else {
        match read_manifest(&dir) {
            Some(manifest) if matches_engine(&manifest) => PackState::Installed,
            None if dir.join(MANIFEST).exists() => PackState::Unverified,
            _ => PackState::Absent,
        }
    }
}

/// Apply a staged download or removal, at app start. Returns whether the
/// installed pack failed its integrity check, so workers leave it unloaded.
pub fn install_staged(app_data_dir: &Path) -> bool {
    let dir = app_data_dir.join(PACK_DIR);
    let staging = app_data_dir.join(STAGING_DIR);

    if safe_directory(&dir).is_ok() && dir.join(REMOVE_MARKER).exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    if safe_directory(&dir).is_ok()
        && read_manifest(&staging)
            .is_some_and(|m| matches_engine(&m) && verify_installed(&staging, &m))
    {
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(e) = std::fs::rename(&staging, &dir) {
            log::warn!("CUDA pack: could not install the staged download: {e}");
        }
    }
    matches!(usable_pack(&dir), Err(Unusable::Damaged))
}

enum Unusable {
    Absent,
    Damaged,
}

/// The installed pack's manifest, if it is built for this engine and intact.
fn usable_pack(dir: &Path) -> Result<Manifest, Unusable> {
    let manifest = read_manifest(dir).ok_or(Unusable::Absent)?;
    if !matches_engine(&manifest) {
        log::warn!(
            "CUDA pack built for engine {}, this build runs {}; download it again",
            manifest.engine,
            transcribe_cpp::version()
        );
        return Err(Unusable::Absent);
    }
    if !verify_installed(dir, &manifest) {
        log::warn!("CUDA pack: library integrity verification failed; download it again");
        return Err(Unusable::Damaged);
    }
    Ok(manifest)
}

/// Register the installed pack's CUDA backend, in an engine worker. Must run
/// before the bundled backends: ggml prefers whichever registers first.
pub fn register(app_data_dir: &Path) {
    let dir = app_data_dir.join(PACK_DIR);
    let Ok(manifest) = usable_pack(&dir) else {
        return;
    };

    // Preloaded so the module's by-name imports resolve to them.
    let (module, runtime) = manifest.files.split_last().expect("manifest is non-empty");
    for file in runtime {
        if let Err(e) = preload(&dir.join(&file.name)) {
            log::warn!("CUDA pack: could not load {}: {e}", file.name);
            return;
        }
    }
    match transcribe_cpp::init_backends(&dir) {
        Ok(()) => log::info!("CUDA pack: registered {}", module.name),
        // No driver, or one too old: the module is skipped and Vulkan serves.
        Err(e) => log::info!("CUDA pack: no CUDA device ({e})"),
    }
}

/// Delete the pack, or mark it for deletion at the next start when an engine
/// worker has it loaded.
pub fn remove(app_data_dir: &Path) -> std::io::Result<()> {
    for name in [PACK_DIR, STAGING_DIR] {
        safe_directory(&app_data_dir.join(name)).map_err(std::io::Error::other)?;
    }
    let _ = std::fs::remove_dir_all(app_data_dir.join(STAGING_DIR));
    let dir = app_data_dir.join(PACK_DIR);
    if !dir.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(&dir).or_else(|_| File::create(dir.join(REMOVE_MARKER)).map(drop))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CudaStatus {
    /// An NVIDIA GPU on a platform the pack is built for; CUDA is hidden otherwise.
    pub supported: bool,
    pub pack: PackState,
    /// Percent of the running download; `None` when idle.
    pub download_progress: Option<u8>,
    /// The running download is unpacking and checking the pack.
    pub verifying: bool,
    /// The latest download attempt, including after it finishes.
    pub attempt: u64,
}

/// `None` until the GPU and the pack on disk have been checked.
#[derive(Clone, PartialEq)]
struct Status(Option<CudaStatus>);

impl Slice for Status {
    fn patch(&self) -> Patch {
        Patch::Cuda(self.0.clone())
    }
}

/// The pack in the app data dir, and the one download of it allowed at a time.
pub struct CudaPack {
    app_data_dir: PathBuf,
    /// The installed pack failed its integrity check at start (see `activate`).
    damaged: bool,
    cancel: Mutex<Option<CancellationToken>>,
    status: Store<Status>,
}

impl CudaPack {
    pub fn new(app_data_dir: PathBuf, damaged: bool) -> Self {
        Self {
            app_data_dir,
            damaged,
            cancel: Mutex::new(None),
            status: Store::new(Status(None)),
        }
    }

    pub fn state(&self) -> PackState {
        match pack_state(&self.app_data_dir) {
            PackState::Installed if self.damaged => PackState::Damaged,
            state => state,
        }
    }

    /// Cancel any download, then delete the pack; one in use goes at the next
    /// start. Blocks on the disk.
    pub fn remove(&self) -> std::io::Result<()> {
        let slot = lock_recovering(&self.cancel);
        if let Some(token) = slot.as_ref() {
            token.cancel();
        }
        remove(&self.app_data_dir)?;
        self.publish_pack(false);
        Ok(())
    }

    /// Check the GPU and the pack on disk again. Blocks on the driver and the
    /// disk, so it runs off the main thread.
    fn publish_pack(&self, clear_progress: bool) -> Committed {
        let (supported, pack) = (supported(), self.state());
        self.status.set(|status| {
            let status = status.0.get_or_insert(CudaStatus {
                supported,
                pack,
                download_progress: None,
                verifying: false,
                attempt: 0,
            });
            status.supported = supported;
            status.pack = pack;
            if clear_progress {
                status.download_progress = None;
                status.verifying = false;
            }
        })
    }

    fn check_pack(&self) {
        let _slot = lock_recovering(&self.cancel);
        self.publish_pack(false);
    }

    fn edit_download(&self, change: impl FnOnce(&mut CudaStatus)) {
        self.status.set(|status| {
            if let Some(status) = status.0.as_mut() {
                change(status);
            }
        });
    }

    pub fn cancel(&self) {
        if let Some(token) = lock_recovering(&self.cancel).as_ref() {
            token.cancel();
        }
    }

    /// Fetch the pack into staging in the background. Its end is also a
    /// notice, for the toast. A running download is left alone. Blocks on the
    /// driver for a first claim, so call it off the runtime.
    pub fn start_download(app: &AppHandle) {
        // Claimed before returning, so the status shows it at once.
        let Some((attempt, cancel)) = app.state::<Self>().claim() else {
            return;
        };
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let pack = app.state::<Self>();
            let result = pack.fetch(&cancel).await;
            let checked = app.clone();
            let after =
                tauri::async_runtime::spawn_blocking(move || checked.state::<Self>().complete())
                    .await
                    .expect("CUDA pack refresh panicked");
            match result {
                Ok(()) => {
                    let _ = CudaDownloadComplete { attempt, after }.emit(&app);
                }
                Err(DownloadError::Cancelled) => {}
                Err(DownloadError::Failed(message)) => {
                    log::warn!("CUDA pack download failed: {message}");
                    let _ = CudaDownloadError {
                        attempt,
                        message,
                        after,
                    }
                    .emit(&app);
                }
            }
        });
    }

    /// Check the GPU and the pack at startup, and re-download a pack installed
    /// before verification existed.
    pub fn check_at_start(app: &AppHandle) {
        let app = app.clone();
        // NVML loads the driver library: keep it off the startup path.
        tauri::async_runtime::spawn_blocking(move || {
            let pack = app.state::<Self>();
            pack.check_pack();
            if pack.state() == PackState::Unverified && supported() {
                log::info!("CUDA pack predates verification; downloading a verified copy");
                Self::start_download(&app);
            }
        });
    }

    fn claim(&self) -> Option<(u64, CancellationToken)> {
        let mut slot = lock_recovering(&self.cancel);
        if slot.is_some() {
            return None;
        }
        if self.status.read(|status| status.0.is_none()) {
            self.publish_pack(false);
        }
        let mut attempt = 0;
        self.edit_download(|status| {
            status.attempt += 1;
            attempt = status.attempt;
            status.download_progress = Some(0);
            status.verifying = false;
        });
        Some((attempt, slot.insert(CancellationToken::new()).clone()))
    }

    fn complete(&self) -> Committed {
        let mut slot = lock_recovering(&self.cancel);
        let committed = self.publish_pack(true);
        *slot = None;
        committed
    }

    async fn fetch(&self, cancel: &CancellationToken) -> Result<(), DownloadError> {
        let app_data_dir = &self.app_data_dir;
        let platform =
            PLATFORM.ok_or_else(|| "CUDA is not available on this platform".to_string())?;
        let (manifest, json, signature) = fetch_manifest(platform).await?;
        if !matches_engine(&manifest) {
            return Err("the published CUDA pack does not match this version"
                .to_string()
                .into());
        }

        let dir = app_data_dir.join(PACK_DIR);
        let staging = app_data_dir.join(STAGING_DIR);
        safe_directory(&dir)?;
        safe_directory(&staging)?;
        std::fs::create_dir_all(&staging).map_err(|e| describe_io(&e))?;
        // Invalidate the completion marker before changing any staged files.
        let _ = std::fs::remove_file(staging.join(MANIFEST));
        let _ = std::fs::remove_file(staging.join(STAMPS));
        let current = read_manifest(&dir).filter(|_| !dir.join(REMOVE_MARKER).exists());

        // Download everything, then unpack and check the pack in one step.
        let total: u64 = manifest.files.iter().map(|f| f.size).sum::<u64>().max(1);
        let mut done = 0;
        let mut downloaded = Vec::new();
        for file in &manifest.files {
            let dest = confined_file(&staging, &file.name)?;
            let unchanged = current.as_ref().is_some_and(|m| {
                m.files
                    .iter()
                    .any(|f| f.name == file.name && f.sha256 == file.sha256)
            });

            // Unchanged files (often the large runtime) are copied, not refetched.
            if unchanged && verified(&confined_file(&dir, &file.name)?, &file.sha256) {
                std::fs::copy(dir.join(&file.name), &dest).map_err(|e| describe_io(&e))?;
            } else if !verified(&dest, &file.sha256) {
                let gz = confined_file(&staging, &format!("{}.gz", file.name))?;
                confined_file(&staging, &format!("{}.part", file.name))?;
                let url = format!("{RELEASES_URL}/{RELEASE_TAG}/{}", file.asset);
                if !archive_complete(&gz, file.size) {
                    download_file(&url, &gz, cancel, file.size, |pct| {
                        let overall = (done + file.size * u64::from(pct) / 100) * 100 / total;
                        self.report(overall);
                    })
                    .await?;
                }
                downloaded.push((gz, dest, file.sha256.clone(), file.unpacked_size));
            }
            done += file.size;
            self.report(done * 100 / total);
        }

        self.edit_download(|status| status.verifying = true);
        let (staged, expected) = (staging.clone(), manifest.clone());
        let cancelled = cancel.clone();
        tokio::task::spawn_blocking(move || {
            for (gz, dest, sha256, size) in downloaded {
                if cancelled.is_cancelled() {
                    return Err(DownloadError::Cancelled);
                }
                unpack(&gz, &dest, &sha256, size)?;
            }
            if !files_verified(&staged, &expected, &[]) {
                return Err("CUDA pack integrity check failed".to_string().into());
            }
            stamp_pack(&staged, &expected).map_err(|e| describe_io(&e).into())
        })
        .await
        .map_err(|e| e.to_string())??;
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        std::fs::write(confined_file(&staging, SIGNATURE)?, signature)
            .map_err(|e| describe_io(&e))?;
        std::fs::write(confined_file(&staging, MANIFEST)?, json).map_err(|e| describe_io(&e).into())
    }

    fn report(&self, pct: u64) {
        let pct = u8::try_from(pct.min(100)).unwrap_or(100);
        self.edit_download(|status| status.download_progress = Some(pct));
    }
}

async fn fetch_manifest(platform: &str) -> Result<(Manifest, Vec<u8>, Vec<u8>), String> {
    let url = format!("{RELEASES_URL}/{RELEASE_TAG}/cuda-pack-{platform}.json");
    let json = fetch_small(&url).await?;
    let signature = fetch_small(&format!("{url}.sig")).await.map_err(|e| {
        format!("CUDA pack signature unavailable; only signed packs are supported: {e}")
    })?;
    let manifest = authenticated_manifest(&json, &signature)?;
    Ok((manifest, json, signature))
}

async fn fetch_small(url: &str) -> Result<Vec<u8>, String> {
    use futures_util::StreamExt;
    let response = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| describe_request_error(&e))?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| describe_request_error(&e))?;
    let mut bytes = Vec::new();
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|e| describe_request_error(&e))?;
        if bytes.len() + chunk.len() > MAX_MANIFEST_BYTES {
            return Err("CUDA manifest/signature exceeds size limit".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "../../../tests/unit/models/cuda/mod.rs"]
mod tests;
