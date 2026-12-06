//! The CUDA pack on disk: its signed manifest, confined paths, unpacking, and
//! the integrity checks a start runs before loading it.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::PLATFORM;
use crate::models::downloader::describe_io;

/// Written last, so its presence marks a complete pack.
pub(super) const MANIFEST: &str = "manifest.json";
pub(super) const SIGNATURE: &str = "manifest.json.sig";
/// Size and modified time of each file as of its last full hash check. A start
/// trusts files that still match it instead of re-hashing ~1 GB.
pub(super) const STAMPS: &str = "verified.json";
pub(super) const MAX_MANIFEST_BYTES: usize = 16 * 1024;
const MAX_LIBRARY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Asks the next start to delete a pack that is loaded and so locked now.
pub(super) const REMOVE_MARKER: &str = "remove";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub platform: String,
    pub release: String,
    /// transcribe-cpp version the module was built from; it must match ours.
    pub engine: String,
    /// In load order: runtime libraries first, the ggml module last.
    pub files: Vec<PackFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct PackFile {
    pub name: String,
    /// Release asset holding the gzipped file.
    pub asset: String,
    /// Of the unpacked file.
    pub sha256: String,
    /// Of the gzipped asset, for progress.
    pub size: u64,
    pub unpacked_size: u64,
}

pub(super) fn authenticated_manifest(json: &[u8], signature: &[u8]) -> Result<Manifest, String> {
    let config: serde_json::Value = serde_json::from_str(include_str!("../../../tauri.conf.json"))
        .map_err(|e| e.to_string())?;
    let key = config["plugins"]["updater"]["pubkey"]
        .as_str()
        .ok_or("updater public key missing")?;
    verify_signature(json, signature, key)?;
    let manifest: Manifest =
        serde_json::from_slice(json).map_err(|e| format!("bad CUDA manifest: {e}"))?;
    validate_manifest(&manifest, PLATFORM.ok_or("CUDA platform unsupported")?)?;
    Ok(manifest)
}

fn verify_signature(json: &[u8], signature: &[u8], key: &str) -> Result<(), String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if json.len() > MAX_MANIFEST_BYTES || signature.len() > MAX_MANIFEST_BYTES {
        return Err("CUDA manifest/signature too large".to_string());
    }
    let decode = |bytes: &[u8]| -> Result<String, String> {
        let decoded = STANDARD
            .decode(bytes.trim_ascii())
            .map_err(|e| e.to_string())?;
        String::from_utf8(decoded).map_err(|e| e.to_string())
    };
    let public_key =
        minisign_verify::PublicKey::decode(&decode(key.as_bytes())?).map_err(|e| e.to_string())?;
    let signature =
        minisign_verify::Signature::decode(&decode(signature)?).map_err(|e| e.to_string())?;
    public_key
        .verify(json, &signature, true)
        .map_err(|e| format!("CUDA manifest signature invalid: {e}"))
}

fn validate_manifest(manifest: &Manifest, platform: &str) -> Result<(), String> {
    let expected = match platform {
        "windows-x86_64" => [
            "cudart64_13.dll",
            "cublasLt64_13.dll",
            "cublas64_13.dll",
            "ggml-cuda.dll",
        ],
        "linux-x86_64" => [
            "libcudart.so.13",
            "libcublasLt.so.13",
            "libcublas.so.13",
            "libggml-cuda.so",
        ],
        _ => return Err("unsupported CUDA platform".to_string()),
    };
    // `release` is not compared: a pack outlives app updates; the engine match decides.
    if manifest.platform != platform || manifest.files.len() != expected.len() {
        return Err("CUDA manifest platform or file set mismatch".to_string());
    }
    for (file, name) in manifest.files.iter().zip(expected) {
        // Exact basenames also reject separators, ADS, prefixes, reserved names,
        // duplicate modules and an unsafe preload order on every platform.
        if file.name != name
            || file.asset != format!("cuda-{platform}-{name}.gz")
            || file.size == 0
            || file.size > MAX_LIBRARY_BYTES
            || file.unpacked_size == 0
            || file.unpacked_size > MAX_LIBRARY_BYTES
            || file.sha256.len() != 64
            || !file
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(format!("invalid CUDA library entry: {}", file.name));
        }
    }
    Ok(())
}

fn is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

pub(super) fn safe_directory(dir: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if !m.is_dir() || is_link(&m) => {
            Err(format!("unsafe CUDA directory: {}", dir.display()))
        }
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn confined_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    safe_directory(dir)?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
    {
        return Err("unsafe CUDA filename".to_string());
    }
    let path = dir.join(name);
    match std::fs::symlink_metadata(&path) {
        Ok(m) if !m.is_file() || is_link(&m) => {
            Err(format!("unsafe CUDA file: {}", path.display()))
        }
        Ok(_) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn read_manifest(dir: &Path) -> Option<Manifest> {
    let read = |name: &str| {
        let path = confined_file(dir, name).ok()?;
        let file = File::open(path).ok()?;
        let limit = MAX_MANIFEST_BYTES as u64;
        if file.metadata().ok()?.len() > limit {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    authenticated_manifest(&read(MANIFEST)?, &read(SIGNATURE)?).ok()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileStamp {
    name: String,
    size: u64,
    modified_nanos: u128,
}

/// The stamp of every manifest file as it is now; `None` if one is unreadable.
fn current_stamps(dir: &Path, manifest: &Manifest) -> Option<Vec<FileStamp>> {
    manifest
        .files
        .iter()
        .map(|file| {
            let metadata = confined_file(dir, &file.name).ok()?.metadata().ok()?;
            let modified = metadata
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            Some(FileStamp {
                name: file.name.clone(),
                size: metadata.len(),
                modified_nanos: modified.as_nanos(),
            })
        })
        .collect()
}

fn read_stamps(dir: &Path) -> Vec<FileStamp> {
    confined_file(dir, STAMPS)
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_stamps(dir: &Path, stamps: &[FileStamp]) -> std::io::Result<()> {
    let path = confined_file(dir, STAMPS).map_err(std::io::Error::other)?;
    std::fs::write(path, serde_json::to_vec(stamps)?)
}

/// Record the current state of a pack that just passed a full check.
pub(super) fn stamp_pack(dir: &Path, manifest: &Manifest) -> std::io::Result<()> {
    let stamps = current_stamps(dir, manifest)
        .ok_or_else(|| std::io::Error::other("CUDA pack file unreadable"))?;
    write_stamps(dir, &stamps)
}

/// Check a pack on disk, hashing only the files that changed since their last
/// full check, and refresh the stamps when it passes.
pub(super) fn verify_installed(dir: &Path, manifest: &Manifest) -> bool {
    let Some(now) = current_stamps(dir, manifest) else {
        return false;
    };
    let known = read_stamps(dir);
    let trusted: Vec<FileStamp> = now
        .iter()
        .filter(|stamp| known.contains(stamp))
        .cloned()
        .collect();
    if !files_verified(dir, manifest, &trusted) {
        return false;
    }
    if known != now {
        if let Err(e) = write_stamps(dir, &now) {
            log::warn!("CUDA pack: could not save its verification stamps: {e}");
        }
    }
    true
}

/// Whether the pack holds exactly the manifest's files, each the right size and
/// hash. Files matching a `trusted` stamp skip the hash.
pub(super) fn files_verified(dir: &Path, manifest: &Manifest, trusted: &[FileStamp]) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    if !entries.into_iter().all(|entry| {
        entry.is_ok_and(|entry| {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            matches!(name, MANIFEST | SIGNATURE | STAMPS | REMOVE_MARKER)
                || manifest.files.iter().any(|file| file.name == name)
        })
    }) {
        return false;
    }
    manifest.files.iter().all(|file| {
        confined_file(dir, &file.name).is_ok_and(|path| {
            path.metadata().is_ok_and(|m| m.len() == file.unpacked_size)
                && (trusted.iter().any(|stamp| stamp.name == file.name)
                    || verified(&path, &file.sha256))
        })
    })
}

pub(super) fn matches_engine(manifest: &Manifest) -> bool {
    manifest.engine == transcribe_cpp::version()
}

/// Fully downloaded by an interrupted run. Unpacking rechecks it and deletes a
/// bad one, so it is refetched.
pub(super) fn archive_complete(gz: &Path, size: u64) -> bool {
    std::fs::metadata(gz).is_ok_and(|m| m.is_file() && m.len() == size)
}

/// Gunzip `gz` into `dest`, keeping it only if it matches `sha256`.
pub(super) fn unpack(gz: &Path, dest: &Path, sha256: &str, size: u64) -> Result<(), String> {
    let parent = dest.parent().ok_or("CUDA destination has no parent")?;
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("bad CUDA filename")?;
    let dest = confined_file(parent, name)?;
    let tmp = confined_file(parent, &format!("{name}.tmp"))?;
    let result = gunzip_hashed(gz, &tmp, size);
    let _ = std::fs::remove_file(gz);

    match result {
        Ok(hash) if hash == sha256 => std::fs::rename(&tmp, dest).map_err(|e| describe_io(&e)),
        Ok(_) => {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("checksum mismatch for {}", dest.display());
            Err("A downloaded CUDA file was damaged. Try again.".to_string())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("unpacking {} failed: {e}", gz.display());
            Err(describe_io(&e))
        }
    }
}

fn gunzip_hashed(gz: &Path, out: &Path, size: u64) -> std::io::Result<String> {
    let reader = flate2::read::GzDecoder::new(BufReader::new(File::open(gz)?));
    let mut writer = BufWriter::new(File::create(out)?);
    let hash = copy_hashed(reader.take(size + 1), &mut writer)?;
    if writer.get_ref().metadata()?.len() > size {
        return Err(std::io::Error::other("CUDA library exceeds size limit"));
    }
    writer.flush()?;
    if writer.get_ref().metadata()?.len() != size {
        return Err(std::io::Error::other("CUDA library size mismatch"));
    }
    Ok(hash)
}

/// A file left by an interrupted download, already complete and intact.
pub(super) fn verified(path: &Path, sha256: &str) -> bool {
    File::open(path)
        .and_then(|f| copy_hashed(BufReader::new(f), std::io::sink()))
        .is_ok_and(|hash| hash == sha256)
}

/// Copy `reader` into `writer`, returning the hex SHA-256 of the bytes.
fn copy_hashed(mut reader: impl Read, mut writer: impl Write) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }
    Ok(hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// Load a library for the life of the process.
pub(super) fn preload(path: &Path) -> Result<(), String> {
    // SAFETY: the CUDA runtime libraries run no initialisers with preconditions.
    #[cfg(unix)]
    let library = unsafe {
        use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};
        Library::open(Some(path), RTLD_NOW | RTLD_GLOBAL)
    };
    #[cfg(not(unix))]
    let library = unsafe { libloading::Library::new(path) };

    std::mem::forget(library.map_err(|e| e.to_string())?);
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/models/cuda/pack.rs"]
mod tests;
