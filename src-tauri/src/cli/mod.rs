//! `nexusvoice <command>`: hands a command to the running app over a pipe,
//! starting the app in the tray if needed, and prints the replies until the app
//! closes the pipe. The app's side is [`answer`].

pub mod answer;
#[cfg(windows)]
mod path;
mod pipe;

use std::io::{IsTerminal, Write};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Starts the app in the tray, without its window.
pub const BACKGROUND_FLAG: &str = "--background";

const START_TIMEOUT: Duration = Duration::from_secs(20);
const START_POLL: Duration = Duration::from_millis(100);

const HELP: &str = "\
Usage: nexusvoice [command]

With no command, opens the app.

Commands:
  serve                 Let your other devices transcribe on this PC, until Ctrl+C
    --model <name>        with this model, downloaded first if needed
    --background          and keep on from the tray
  serve stop            Stop letting them
  models                List the models, and which one is in use
  model <name>          Switch to a model, downloaded first if needed
  status                Show who transcribes, with which model, and for whom
  help                  Show this
  version               Show the version";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Request {
    Serve {
        model: Option<String>,
        background: bool,
        /// Whether this command started the app, which then closes with it.
        started: bool,
    },
    StopServing,
    Models,
    UseModel(String),
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Reply {
    Line(String),
    /// Replaces the progress before it.
    Progress(String),
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Ask(Request),
    Help,
    Version,
    /// For the installer: put `nexusvoice` on the PATH, or take it off.
    #[cfg(windows)]
    OnPath(bool),
}

/// `None` when `args` open the app instead: none, or its own flags.
fn parse(args: &[&str]) -> Option<Result<Command, String>> {
    let command = match args {
        ["help" | "--help" | "-h"] => Command::Help,
        ["version" | "--version" | "-V"] => Command::Version,
        ["status"] => Command::Ask(Request::Status),
        ["models"] => Command::Ask(Request::Models),
        ["model", name] => Command::Ask(Request::UseModel((*name).to_string())),
        ["serve", "stop"] => Command::Ask(Request::StopServing),
        ["serve", options @ ..] => return Some(parse_serve(options).map(Command::Ask)),
        #[cfg(windows)]
        ["path", "add"] => Command::OnPath(true),
        #[cfg(windows)]
        ["path", "remove"] => Command::OnPath(false),
        ["model"] => return Some(Err("Which model? `nexusvoice models` lists them.".into())),
        [] => return None,
        [flag, ..] if flag.starts_with('-') => return None,
        _ => return Some(Err(format!("There is no command \"{}\".", args.join(" ")))),
    };
    Some(Ok(command))
}

fn parse_serve(mut options: &[&str]) -> Result<Request, String> {
    let (mut model, mut background) = (None, false);
    loop {
        options = match options {
            [] => {
                return Ok(Request::Serve {
                    model,
                    background,
                    started: false,
                })
            }
            [BACKGROUND_FLAG, rest @ ..] => {
                background = true;
                rest
            }
            ["--model", name, rest @ ..] => {
                model = Some((*name).to_string());
                rest
            }
            ["--model"] => return Err("Which model? `nexusvoice models` lists them.".into()),
            [other, ..] => return Err(format!("`serve` doesn't take \"{other}\".")),
        };
    }
}

/// Run the command this program was started with, if any. Returns its exit code.
pub fn run(identifier: &str) -> Option<i32> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let command = parse(&args)?;
    #[cfg(windows)]
    use_terminal();
    let done = command
        .map_err(|message| format!("{message} See `nexusvoice help`."))
        .and_then(|command| match command {
            Command::Ask(request) => ask(identifier, request),
            Command::Help => {
                println!("{HELP}");
                Ok(())
            }
            Command::Version => {
                println!("NexusVoice {}", env!("CARGO_PKG_VERSION"));
                Ok(())
            }
            #[cfg(windows)]
            Command::OnPath(wanted) => path::set(wanted),
        });
    Some(match done {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    })
}

/// A release build is a windowed program, so it starts without its terminal.
/// Attaching replaces the outputs, so redirected ones are put back.
#[cfg(windows)]
fn use_terminal() {
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };
    let outputs = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    // SAFETY: takes no pointers. Attaching fails with no terminal, or when
    // already attached; both are fine.
    unsafe {
        let redirected = outputs.map(|output| GetStdHandle(output));
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        for (output, handle) in outputs.into_iter().zip(redirected) {
            if let Some(handle) = handle.ok().filter(|handle| !handle.is_invalid()) {
                let _ = SetStdHandle(output, handle);
            }
        }
    }
}

/// Don't let the app inherit this command's outputs: a script reading them
/// would wait for the app to close.
#[cfg(windows)]
fn keep_terminal() {
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE_FLAGS, HANDLE_FLAG_INHERIT};
    use windows::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: takes no pointers.
        unsafe {
            if let Ok(handle) = GetStdHandle(stream) {
                let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
}

fn ask(identifier: &str, mut request: Request) -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(async {
            let app = match pipe::connect(identifier).await {
                Ok(app) => app,
                Err(e) if !pipe::is_absent(&e) => {
                    return Err(format!("Couldn't reach NexusVoice: {e}"));
                }
                Err(_) if matches!(request, Request::Status | Request::StopServing) => {
                    println!("NexusVoice isn't running.");
                    return Ok(());
                }
                Err(_) => {
                    if let Request::Serve { started, .. } = &mut request {
                        *started = true;
                    }
                    start_app(identifier).await?
                }
            };
            relay(app, &request)
                .await
                .map_err(|e| format!("Lost the connection to NexusVoice: {e}"))?
        })
}

async fn start_app(identifier: &str) -> Result<pipe::Client, String> {
    eprintln!("Starting NexusVoice...");
    // An AppImage unmounts its program when this command ends.
    let program = std::env::var_os("APPIMAGE")
        .map(Into::into)
        .map_or_else(std::env::current_exe, Ok)
        .map_err(|e| e.to_string())?;
    let mut app = std::process::Command::new(program);
    app.arg(BACKGROUND_FLAG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Ctrl+C must not kill the app: it closes by itself when `serve` ends.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows::Win32::System::Threading::DETACHED_PROCESS;
        app.creation_flags(DETACHED_PROCESS.0);
        keep_terminal();
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        app.process_group(0);
    }
    app.spawn()
        .map_err(|e| format!("Couldn't start NexusVoice: {e}"))?;
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        tokio::time::sleep(START_POLL).await;
        if let Ok(app) = pipe::connect(identifier).await {
            return Ok(app);
        }
    }
    Err("NexusVoice didn't start. Open it to see what's wrong.".to_string())
}

/// Send `request` and print the replies. The inner error is the app's.
async fn relay(app: pipe::Client, request: &Request) -> std::io::Result<Result<(), String>> {
    let (replies, mut requests) = tokio::io::split(app);
    requests.write_all(&line_of(request)).await?;
    let mut replies = BufReader::new(replies).lines();
    let live = std::io::stdout().is_terminal();
    let mut progress = 0;
    while let Some(line) = replies.next_line().await? {
        let reply = serde_json::from_str(&line)?;
        if progress > 0 && !matches!(reply, Reply::Progress(_)) {
            print!("\r{:progress$}\r", "");
            progress = 0;
        }
        match reply {
            Reply::Line(text) => println!("{text}"),
            Reply::Progress(text) if live => {
                print!("\r{text:progress$}");
                progress = text.chars().count();
            }
            Reply::Progress(_) => {}
            Reply::Failed(message) => return Ok(Err(message)),
        }
        std::io::stdout().flush()?;
    }
    Ok(Ok(()))
}

fn line_of(message: &impl Serialize) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).expect("messages serialize");
    line.push(b'\n');
    line
}

#[cfg(test)]
#[path = "../../tests/unit/cli/mod.rs"]
mod tests;
