<div align="center">

<img src="src-tauri/icons/128x128.png" alt="NexusVoice logo" width="96" />

# NexusVoice

**Hold a hotkey. Speak. Text appears wherever your cursor is.**

A lightweight, privacy-first voice-to-text desktop app. Transcription runs entirely on your machine, or on a server you host yourself — no cloud, no subscriptions.

<br/>

![Tauri](https://img.shields.io/badge/Tauri_2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust_1.101-CE422B?style=for-the-badge&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React_19-61DAFB?style=for-the-badge&logo=react&logoColor=black)
![TypeScript](https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&logo=typescript&logoColor=white)
![Tailwind](https://img.shields.io/badge/Tailwind_v4-38BDF8?style=for-the-badge&logo=tailwindcss&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-003B57?style=for-the-badge&logo=sqlite&logoColor=white)
![Speech to Text](https://img.shields.io/badge/Speech_to_Text-412991?style=for-the-badge&logoColor=white)

<br/>

![Platform](https://img.shields.io/badge/Platform-Windows_%7C_Linux-0078D4?style=flat-square)
![License](https://img.shields.io/badge/License-MIT-green?style=flat-square)
![Version](https://img.shields.io/badge/Version-v1.28.0-violet?style=flat-square)

</div>

---

## What is NexusVoice?

NexusVoice is a push-to-talk voice transcription tool that lives in your system tray. Press your hotkey, speak, release — your words are transcribed locally and pasted directly into whatever app has focus. No internet required after the model downloads.

---

## Features

- **Push-to-talk** — hold any custom hotkey to record, release to transcribe and paste
- **Live streaming transcription** — your speech is transcribed as you talk, so there's barely anything left to process when you release the hotkey
- **Dictation Mode** — a hands-free alternative: press a hotkey to start, then pause/resume and save from the pill or by hotkey — ideal for longer, uninterrupted dictation
- **Microphone selection** — pick which input device records your voice (Settings → Recording); defaults to the system default and falls back to it automatically if your chosen mic is unplugged. After 60 seconds idle the mic pauses, so your next recording still starts at once; you can have it stay on or close instead
- **100% local** — transcription runs entirely on your machine, nothing is sent to the cloud
- **Your own server (optional)** — transcribe on another computer of yours, such as one with a better GPU, by [connecting to NexusVoice there](#use-another-pc-as-a-server-optional). Off by default
- **GPU-accelerated** — Vulkan on NVIDIA, AMD and Intel GPUs, with optional CUDA on NVIDIA; falls back to CPU
- **Live transcript in the pill (optional)** — the pill expands into a card and fills in as you speak, on any model. Off by default (Settings → Pill)
- **Start sound (optional)** — a short chime once the microphone is listening. Off by default (Settings → Recording)
- **Smart model selection** — picks the best model for your hardware automatically
- **First-run model picker** — choose your model on first launch with a hardware-aware recommendation, then download on demand
- **Personal dictionary** — map spoken words to their correct form (e.g. "gonna" → "going to"), including names speech-to-text splits into several words ("next js" → "Next.js")
- **Learns from your corrections (optional)** — fix a misheard name in the text box after a paste and it goes into your dictionary. Read only on your PC, never in password fields; works in apps that share their text with screen readers. English only, off by default (Settings → Recording)
- **Filler words removed** — "uh", "umm" and "hmm" are dropped from every transcript, plus "um", "er" and "ah" in English, with or without smart formatting
- **Speech cleanup (optional)** — a small model on your PC (27 MB, downloaded when you turn it on) also takes out repeated words, false starts and corrections like "at two, no, three". English only, off by default (Settings → Recording)
- **Paste shortcut that fits the app (Windows)** — pastes with Ctrl+Shift+V in terminals and Ctrl+V everywhere else; or choose Ctrl+V, Ctrl+Shift+V, Shift+Insert or copy only (Settings → Recording)
- **Your clipboard kept (Windows)** — whatever you had copied is put back after the paste, and the transcript stays out of clipboard history
- **Unload when idle (optional)** — free the model's memory after 2, 5, 10, 15 or 60 minutes without dictation (Settings → Recording); the next dictation reloads it
- **Smart formatting (optional)** — clean up punctuation and turn spoken lists into real lists using any OpenAI-compatible LLM. Off by default; works fully local with Ollama or LM Studio, or with a cloud provider (OpenAI, OpenRouter, Anthropic) if you prefer
- **8 themes** — Steel, Midnight, Mocha, Crimson (dark) + Canvas, Dawn, Breeze, Blossom (light)
- **Compact pill overlay** — draggable recording indicator that stays on top while you work
- **Dashboard** — transcription history, word count and session stats; search it, filter by date or by the app you dictated into (with one-click 7-day, 30-day and this-month ranges), and export what it shows
- **Transcribe audio files** — import a WAV, MP3, M4A, FLAC or OGG file (up to an hour): it lands in History at once and transcribes in the background, with progress and Cancel in its own row. Files and re-transcriptions queue, and a dictation always goes first
- **Saved dictation audio** — your last few entries keep their audio, stored locally, so you can replay one or transcribe it again with your active model (and undo). Choose how many, or switch it off, in Settings; pinned entries keep theirs
- **System tray** — runs silently in the background

---

## How It Works

```
App launch       →  model loaded and warmed up in the background
Hotkey held      →  cpal captures mic audio from your selected input device
                    (capture starts before "recording" is reported, so the
                    first words aren't clipped)
While speaking   →  audio is transcribed continuously in the background; text
                    only becomes final once two consecutive passes agree on it
                 →  silent lead-in is trimmed and the audio is
                    level-normalised before it reaches the model
Hotkey released  →  a brief post-roll captures trailing speech, then only the
                    undecoded tail is transcribed
                 →  filler words removed; with speech cleanup on, false starts
                    and corrections too
                 →  (optional) transcript reformatted by your chosen LLM
                 →  dictionary corrections applied
                 →  text written to clipboard + pasted with the shortcut that
                    fits the app; on Windows the previous clipboard returns
                    once the app has read it
```

Transcription runs while you speak rather than waiting until you finish, so releasing the hotkey only leaves the last few seconds to process — the longer you talk, the bigger the saving. Each pass re-reads the recent audio in full sentence context, and a word is only committed once two consecutive passes agree on it, so accuracy matches decoding everything at the end. A later pass can still correct a word it guessed at the very end of the audio.

The engine pre-loads at launch so the first transcription is instant. If it isn't ready yet, or the clip is very short, the whole recording is simply decoded in one pass on release.

If **Smart Formatting** is enabled, the transcript is sent to your configured LLM endpoint for cleanup before pasting; otherwise the raw transcript is pasted as-is. If the formatter is unreachable or errors, it transparently falls back to the raw transcript.

---

## Models

Nineteen models across the Whisper, Parakeet, Nemotron, Qwen3-ASR, Canary,
Moonshine, Granite and Cohere families. A few of the picks:

| Model                       |   Size   | Notes                              |
|-----------------------------|:--------:|------------------------------------|
| Cohere Transcribe 2.0       | 1.8&nbsp;GB | Top accuracy in 14 languages, best on GPU |
| Whisper Large v3 Turbo      | 693&nbsp;MB | 99 languages, fast on GPU       |
| Whisper Medium              | 583&nbsp;MB | Great accuracy, runs well on CPU |
| Parakeet Unified EN 0.6B    | 602&nbsp;MB | Live or on-release, English only |
| Parakeet TDT 0.6B v3        | 610&nbsp;MB | Multilingual, very fast         |
| Nemotron ASR Streaming 0.6B | 621&nbsp;MB | Live, built for realtime dictation |
| Cohere Transcribe 2.0 Nano  | 421&nbsp;MB | Strong accuracy in 14 languages, small |
| Moonshine Streaming Small   | 199&nbsp;MB | Live, low memory use            |
| Whisper Tiny                | 44&nbsp;MB  | Fastest, lowest accuracy        |

Models marked **live** are fed audio incrementally and own their decode session; the rest re-read a growing window instead. Both transcribe while you speak, so either can drive the live transcript card. All run locally, and all are quantized for smaller downloads and faster inference at near-identical accuracy. On first launch a model picker lets you choose — the app recommends the best one for your hardware. You can change it anytime in Settings → Models, where you can also delete downloaded models. Models download from HuggingFace and are cached locally.

---

## Command line

`nexusvoice` works in any terminal, and starts the app in the tray if it isn't running:

| Command | What it does |
|---|---|
| `nexusvoice serve` | Share this PC with your other devices until Ctrl+C, and show what they do. An app it started closes with it, unless you opened its window |
| `nexusvoice serve --background` | Share it and keep on from the tray, for a startup script |
| `nexusvoice serve --model <name>` | Share it with that model, downloaded first if needed |
| `nexusvoice serve stop` | Stop sharing |
| `nexusvoice models` | List the models, and which one is in use |
| `nexusvoice model <name>` | Switch to a model, downloaded first if needed |
| `nexusvoice status` | Show who transcribes, with which model, and whether this PC is shared |

On Windows, open a new terminal after installing. The AppImage takes the same commands after its own file name.

---

## Use another PC as a server (optional)

NexusVoice on one computer can transcribe for your others, such as a laptop using the GPU in your desktop. Your history, dictionary, hotkeys and formatting stay on the device you dictate on; only the audio is sent, and the text comes back.

1. On the computer that will transcribe, open **Settings → Models**, choose **Server settings** from the **Runs on** list, and turn on **Share this PC**. If Windows Firewall asks, allow it on private networks. It listens on port `7870`.
2. On the device you dictate on, open the same **Server settings**, and under **Use a server** enter the address and API key the other computer shows. You can save several servers and switch between them, or back to this PC, from the **Runs on** list.

You then pick, download and delete that computer's models from either one. NexusVoice has to stay open there; the tray is enough. From a terminal, `nexusvoice serve` does the same (see [Command line](#command-line)). When both dictate at once, the person at that computer goes first.

**From another network**, use one of:

- [Tailscale](https://tailscale.com), with the computer's Tailscale address
- a port forward over SSH or in VS Code, with `http://localhost:7870` as the address
- a reverse proxy with HTTPS that passes WebSockets through

The connection isn't encrypted by itself, so never expose the port directly to the internet, and leave **Require an API key** on unless you trust everyone on the network.

---

## Smart Formatting (optional)

By default NexusVoice pastes the raw transcription. Enable **Smart Formatting** (Settings → Recording) to have an LLM clean up punctuation and infer structure — e.g. turning a spoken "first… second… third…" into a real numbered list — before pasting.

It connects to Anthropic's Messages API or any **OpenAI-compatible** chat endpoint. Presets prefill the base URL; you supply the model name and (where needed) an API key:

| Provider | Local? | Notes |
|----------|--------|-------|
| Ollama | ✅ | `http://localhost:11434/v1`, no key needed |
| LM Studio | ✅ | `http://localhost:1234/v1`, no key needed |
| OpenAI | ☁️ | requires API key |
| OpenRouter | ☁️ | requires API key |
| Anthropic | ☁️ | requires API key; endpoint is fixed, no base URL needed |
| Custom | — | any other OpenAI-compatible endpoint |

Use a small **instruct** model (e.g. `qwen2.5-3b-instruct`) — not a reasoning/thinking model — for the best speed and most faithful formatting. The feature is off by default; with Ollama or LM Studio it stays fully on-device.

---

## Tech Stack

| Layer | Technology |
|-------|-----------|
| Desktop runtime | Tauri 2 |
| Backend | Rust 1.99 |
| Audio capture | cpal |
| Transcription | transcribe-cpp (ggml) |
| Voice activity detection | earshot (pure Rust) |
| GPU inference | Vulkan (NVIDIA, AMD, Intel) and optional CUDA (NVIDIA), resolved at runtime |
| Use as a server | WebSocket (axum, tokio-tungstenite) with Opus audio |
| Smart formatting | Ollama, LM Studio, OpenAI, OpenRouter, Anthropic, or any OpenAI-compatible endpoint over HTTP |
| Database | SQLite via sqlx |
| Frontend | React 19 + TypeScript |
| Styling | Tailwind CSS v4 + shadcn/ui |
| State | TanStack Query (app data), Zustand (UI) |
| Icons | Phosphor Icons |

---

## Installation

Download the latest build for your platform from [Releases](../../releases/latest):

**Windows**

| Installer | Who it's for |
|-----------|-------------|
| `NexusVoice_x.x.x_x64-setup.exe` | Everyone — CPU + GPU (Intel, AMD, NVIDIA); CUDA is an in-app download |

**Linux**

| Build | Who it's for |
|-------|-------------|
| `NexusVoice_x.x.x_amd64.AppImage` | Recommended — runs anywhere and **auto-updates in place** |
| `NexusVoice_x.x.x_amd64.deb` | Debian, Ubuntu, Zorin — update via `apt` |
| `NexusVoice_x.x.x.x86_64.rpm` | Fedora, RHEL — update via `dnf` |

Only the AppImage can update itself: Tauri's updater has no `.deb`/`.rpm`
installer, so package installs are updated through the package manager.

One build covers every machine: GPU backends are loaded at runtime and the CPU
path is selected per instruction set. On NVIDIA GPUs the app offers an optional
CUDA download (about 500 MB, needs driver 580+) from first-run setup or
Settings → About.

**Requirements:**
- **Windows:** Windows 10 1803+ or Windows 11 (WebView2 is pre-installed).
- **Linux:** WebKitGTK 4.1 (`libwebkit2gtk-4.1`) and `libxdo3`, both pulled in automatically by the `.deb`/`.rpm`, which also recommend `xdotool`. For GPU acceleration, install your distro's Vulkan driver (Mesa for AMD/Intel, the NVIDIA driver for NVIDIA).

No Rust, Node, CMake, or any dev tools needed on the target machine.

### Linux setup

Wayland does not let an application send keystrokes or claim a global hotkey on
its own, so two things need a one-time setup on Wayland desktops. Neither is
needed on X11 beyond installing `xdotool`.

**1. Install a text-injection tool** — unless your desktop provides one.
NexusVoice first asks the desktop portal for permission to type, which needs
nothing installed and works on current GNOME and KDE. Where the portal is
unavailable, it falls back to a helper tool. Settings › Recording
shows which one is in use, or how to install one.

| Desktop | Install |
|---------|---------|
| X11 (any) | `sudo apt install xdotool` |
| GNOME / KDE Wayland | usually nothing — approve the portal prompt on first use |
| GNOME (portal unavailable) | `sudo apt install ydotool` (see below) |
| sway / wlroots | `sudo apt install wtype` |

GNOME may open the prompt, called "Remote Desktop", behind your other windows.
Turn on **Allow Remote Interaction** in it and press **Share**. It is asked once.

`ydotool` works on every compositor because it writes through `/dev/uinput`,
below the display server. The 1.x release needs its daemon running
(`sudo systemctl enable --now ydotool`). Debian and Ubuntu ship the older 0.1.x,
which has no service file and works without the daemon as long as your user can
write `/dev/uinput` (for example through the `input` group). NexusVoice
handles either release.

**2. Bind the dictation shortcut yourself.** On Wayland the compositor owns key
grabs, so add a custom shortcut in your desktop's keyboard settings pointing at:

```
nexusvoice --toggle-dictation
```

`--commit-dictation` and `--cancel-dictation` are also available, and
`pkill -USR2 nexusvoice` toggles dictation if you prefer a signal.

> _macOS support is implemented in the codebase but not yet distributed — macOS builds require Apple code-signing/notarization, which is planned for a future release._

---

## Building from Source

**Prerequisites:**
- [Rust](https://rustup.rs/) (stable)
- [Bun](https://bun.sh/) 1.3+
- [CMake](https://cmake.org/) 3.28+
- [LLVM/Clang](https://releases.llvm.org/) 17+

```bash
git clone https://github.com/Ved-Padmawar/NexusVoice.git
cd NexusVoice
bun install
bun run tauri build
```

Installer output: `src-tauri/target/release/bundle/`

**Dev server:**
```bash
bun run tauri dev
```

---

## Usage

1. Launch NexusVoice — it appears in the system tray
2. Go to **Settings → Recording** and set your recording hotkey (and, optionally, a separate Dictation hotkey)
3. Choose your model in the first-run picker — the recommended one is pre-selected for your hardware
4. Click into any text field in any app
5. **Push-to-talk:** hold your hotkey → speak → release
6. **Dictation Mode:** press your dictation hotkey to start, pause/resume as needed, then save from the pill or the commit hotkey
7. Your transcribed text is pasted automatically

---

## Privacy

All **audio processing and transcription happen locally** on your device — audio is never transmitted anywhere unless you connect to a server of your own. Saved dictation audio stays on your disk, and you can delete it or switch it off in Settings. The only network request in the default setup is the one-time model download from HuggingFace.

**Using another PC as a server** is **off by default**. When you connect to one in Settings → Models, your audio is sent there, and only there, to be transcribed. A computer that acts as the server accepts only devices with its API key, unless you turn that off.

**Smart Formatting** is also **off by default**. When enabled, your transcript text (never the audio) is sent to whichever LLM endpoint you configure. Point it at a local server (Ollama or LM Studio) to keep everything on-device, or at a cloud provider (OpenAI, OpenRouter) if you choose — in which case the transcript text is sent to that provider. The choice, and whether to enable it at all, is entirely yours.

---

## Acknowledgements

Live transcription for single-shot models uses the LocalAgreement-2 policy from [whisper_streaming](https://github.com/ufal/whisper_streaming) by ÚFAL, Charles University. See Macháček, Dabre & Bojar, [*Turning Whisper into Real-Time Transcription System*](https://aclanthology.org/2023.ijcnlp-demo.3/) (IJCNLP-AACL 2023).
