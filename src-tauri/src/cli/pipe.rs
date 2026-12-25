//! The pipe between a command and the running app. Only the user who runs the
//! app can reach it.

use std::io;

#[cfg(windows)]
pub use windows::{connect, is_absent, Client, Listener};

#[cfg(unix)]
pub use unix::{connect, is_absent, Client, Listener};

#[cfg(windows)]
mod windows {
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };
    use windows::Win32::Foundation::ERROR_PIPE_BUSY;

    use super::io;

    pub type Client = NamedPipeClient;

    /// Everyone on the PC sees the same pipes, so the name holds the user's.
    /// Others can't write to it, by the default access rights.
    fn name(identifier: &str) -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        format!(r"\\.\pipe\{identifier}.{user}")
    }

    pub async fn connect(identifier: &str) -> io::Result<Client> {
        loop {
            match ClientOptions::new().open(name(identifier)) {
                // The app is about to listen again.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0.cast_signed()) => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                opened => return opened,
            }
        }
    }

    /// Whether `connect` failed because the app isn't running.
    pub fn is_absent(error: &io::Error) -> bool {
        error.kind() == io::ErrorKind::NotFound
    }

    pub struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub fn new(identifier: &str) -> io::Result<Self> {
            let name = name(identifier);
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)?;
            Ok(Self { name, next })
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            self.next.connect().await?;
            let next = ServerOptions::new().create(&self.name)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use tokio::net::{UnixListener, UnixStream};

    use super::io;

    pub type Client = UnixStream;

    fn path(identifier: &str) -> io::Result<PathBuf> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))
            .ok_or_else(|| io::Error::other("neither XDG_RUNTIME_DIR nor HOME is set"))?;
        Ok(dir.join(format!("{identifier}.sock")))
    }

    pub async fn connect(identifier: &str) -> io::Result<Client> {
        UnixStream::connect(path(identifier)?).await
    }

    /// Whether `connect` failed because the app isn't running. A crash leaves
    /// the socket behind.
    pub fn is_absent(error: &io::Error) -> bool {
        matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        )
    }

    pub struct Listener(UnixListener);

    impl Listener {
        /// Replaces a socket a crash left behind: only one copy of the app runs.
        pub fn new(identifier: &str) -> io::Result<Self> {
            let path = path(identifier)?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let listener = UnixListener::bind(&path)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self(listener))
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            self.0.accept().await.map(|(stream, _)| stream)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cli/pipe.rs"]
mod tests;
