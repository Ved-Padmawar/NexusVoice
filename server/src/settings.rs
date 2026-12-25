//! What survives a restart: the API key and the selected model.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::sync::lock_recovering;
use serde::{Deserialize, Serialize};

const FILE: &str = "settings.json";
const KEY_BYTES: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    api_key: String,
    model: Option<String>,
}

pub struct Settings {
    path: PathBuf,
    api_key: String,
    model: Mutex<Option<String>>,
}

impl Settings {
    /// Read the saved settings, or start new ones with a random API key.
    pub fn open(data_dir: &Path) -> io::Result<Self> {
        let path = data_dir.join(FILE);
        let saved = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| io::Error::other(format!("{} is damaged: {e}", path.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let saved = Saved {
                    api_key: new_api_key()?,
                    model: None,
                };
                write(&path, &saved)?;
                saved
            }
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            api_key: saved.api_key,
            model: Mutex::new(saved.model),
        })
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn model(&self) -> Option<String> {
        lock_recovering(&self.model).clone()
    }

    pub fn set_model(&self, id: Option<&str>) -> io::Result<()> {
        // Held through the write, so concurrent saves land in order.
        let mut model = lock_recovering(&self.model);
        let saved = Saved {
            api_key: self.api_key.clone(),
            model: id.map(str::to_string),
        };
        write(&self.path, &saved)?;
        *model = saved.model;
        Ok(())
    }
}

fn new_api_key() -> io::Result<String> {
    let mut bytes = [0u8; KEY_BYTES];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(KEY_BYTES * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// Replace the file in one step, so a crash never leaves half of it.
fn write(path: &Path, saved: &Saved) -> io::Result<()> {
    let next = path.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // It holds the API key.
        options.mode(0o600);
    }
    let mut file = options.open(&next)?;
    file.write_all(&serde_json::to_vec_pretty(saved)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(next, path)
}

#[cfg(test)]
#[path = "../tests/unit/settings.rs"]
mod tests;
