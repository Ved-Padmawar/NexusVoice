//! Command-line options.

use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, clap::Parser)]
#[command(version, about)]
pub struct Config {
    /// Address and port to listen on.
    #[arg(long, default_value = "0.0.0.0:7870")]
    pub bind: SocketAddr,
    /// Where models, settings and the CUDA pack are kept [default: the user's
    /// local data folder]
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Run without CUDA, deleting its download if there is one.
    #[arg(long)]
    pub no_cuda: bool,
}

impl Config {
    pub fn data_dir(&self) -> io::Result<PathBuf> {
        let dir = match &self.data_dir {
            Some(dir) => dir.clone(),
            None => dirs::data_local_dir()
                .ok_or_else(|| io::Error::other("no local data folder; pass --data-dir"))?
                .join("nexusvoice-server"),
        };
        std::fs::create_dir_all(&dir)?;
        // Absolute: the engine's worker processes are handed this path.
        std::path::absolute(dir)
    }
}
