use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn main() {
    // On Windows transcribe-cpp-sys already puts its DLLs beside the executable.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    // Otherwise the rpath isn't inherited by the ggml modules transcribe dlopen's.
    println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
    stage_runtime_libs(&executable_dir());
}

/// `target/<profile>`, the folder holding `build/`, which `OUT_DIR` is inside.
fn executable_dir() -> PathBuf {
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    out_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR is inside a build directory")
        .to_path_buf()
}

/// Copy transcribe-cpp's shared libraries and ggml backend modules into `dest`.
/// Without them beside the executable the engine finds no compute device.
fn stage_runtime_libs(dest: &Path) {
    // The shared libs, and the dlopen'd backend modules: often one directory.
    let dirs: BTreeSet<PathBuf> = [
        "DEP_TRANSCRIBE_CPP_RUNTIME_DIR",
        "DEP_TRANSCRIBE_CPP_MODULE_DIR",
    ]
    .into_iter()
    .filter_map(|key| {
        println!("cargo:rerun-if-env-changed={key}");
        std::env::var_os(key).map(PathBuf::from)
    })
    .collect();

    let mut copied = 0;
    for dir in &dirs {
        println!("cargo:rerun-if-changed={}", dir.display());
        let entries =
            std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
        for path in entries.flatten().map(|entry| entry.path()) {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            // Versioned names too (libfoo.so.0.2.0).
            if path.extension().is_some_and(|ext| ext == "so") || name.contains(".so.") {
                std::fs::copy(&path, dest.join(name))
                    .unwrap_or_else(|e| panic!("copy {}: {e}", path.display()));
                copied += 1;
            }
        }
    }
    assert!(
        copied > 0,
        "no transcribe-cpp libraries found under {dirs:?}"
    );
}
