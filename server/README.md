# NexusVoice server

Runs NexusVoice's transcription on another machine, such as a PC with a GPU.
The app sends what you say and gets text back. This folder stands alone: it is
not part of the app, and you can copy just this folder.

## Run it

You need [Rust](https://rustup.rs), CMake, a C++ compiler and libclang
(LLVM). Then, in this folder:

```sh
cargo run --release
```

On Windows, set `LIBCLANG_PATH` to `C:\Program Files\LLVM\bin` if the build
can't find libclang.

It prints a URL and an API key. Enter both in the app, then download and pick a
model there. The key and models are kept across restarts.

| Option | What it does |
|---|---|
| `--bind <address:port>` | Where to listen. Default `0.0.0.0:7870` |
| `--data-dir <folder>` | Where models, the key and CUDA are kept |
| `--no-cuda` | Run without CUDA, and delete its download |

## GPU

- **NVIDIA** (GTX 16 / RTX 20 or newer, driver 580+): CUDA is downloaded and
  installed on the first start. No CUDA toolkit needed.
- **AMD and Intel**: install the [Vulkan SDK](https://vulkan.lunarg.com), then
  run `cargo run --release --features vulkan`.
- **Anything else** runs on the CPU, which is slower.

## Reaching it

- **Same network:** use the printed URL, and allow the port in the machine's
  firewall.
- **From elsewhere:** use [Tailscale](https://tailscale.com), or a reverse proxy
  with HTTPS that passes WebSockets through.

The server itself does not encrypt traffic. Never expose its port directly to
the internet.

## Good to know

- One model is loaded at a time, shared by everyone connected.
- Dictations take turns. It is made for one person with several devices.
- Set `RUST_LOG=debug` for more logs.
- The protocol is described in [`src/protocol.rs`](src/protocol.rs).
