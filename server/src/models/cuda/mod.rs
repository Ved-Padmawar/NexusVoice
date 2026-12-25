//! Optional CUDA pack (ggml-cuda module + CUDA runtime), downloaded on demand
//! for NVIDIA GPUs, loaded by the engine workers. Downloads are staged and
//! swapped in at the next start, since loaded libraries cannot be replaced.
//!
//! - `pack`: the pack on disk: its signed manifest, safe paths, unpacking and
//!   integrity checks.

mod pack;

use std::fs::File;
use std::path::Path;

use tokio_util::sync::CancellationToken;

use self::pack::{
    archive_complete, authenticated_manifest, confined_file, files_verified, matches_engine,
    preload, read_manifest, safe_directory, stamp_pack, unpack, verified, verify_installed,
    Manifest, MANIFEST, MAX_MANIFEST_BYTES, REMOVE_MARKER, SIGNATURE, STAMPS,
};
use crate::models::downloader::{
    describe_io, describe_request_error, download_file, DownloadError,
};

const PACK_DIR: &str = "cuda";
const STAGING_DIR: &str = "cuda.next";

const RELEASES_URL: &str = "https://github.com/Ved-Padmawar/NexusVoice/releases/download";
/// The `NexusVoice` release whose pack was built from our transcribe-cpp version.
/// Raise the two together.
const RELEASE_TAG: &str = "v1.24.2";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackState {
    Absent,
    /// Unsigned, so never loaded: installed before verification existed.
    Unverified,
    /// Usable by this build; loaded unless the driver is missing or too old.
    Installed,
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

/// What a running [`download`] is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Percent of the pack fetched.
    Downloading(u8),
    /// Unpacking and checking the pack.
    Verifying,
}

/// Fetch the pack into staging, for [`install_staged`] to apply.
pub async fn download(
    app_data_dir: &Path,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(Progress),
) -> Result<(), DownloadError> {
    let platform = PLATFORM.ok_or_else(|| "CUDA is not available on this platform".to_string())?;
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
                    on_progress(percent(overall));
                })
                .await?;
            }
            downloaded.push((gz, dest, file.sha256.clone(), file.unpacked_size));
        }
        done += file.size;
        on_progress(percent(done * 100 / total));
    }

    on_progress(Progress::Verifying);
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
    std::fs::write(confined_file(&staging, SIGNATURE)?, signature).map_err(|e| describe_io(&e))?;
    std::fs::write(confined_file(&staging, MANIFEST)?, json).map_err(|e| describe_io(&e).into())
}

fn percent(pct: u64) -> Progress {
    Progress::Downloading(u8::try_from(pct.min(100)).unwrap_or(100))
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
