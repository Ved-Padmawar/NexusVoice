use super::*;

fn install(dir: &Path, engine: &str) {
    let manifest = Manifest {
        platform: PLATFORM.unwrap().to_string(),
        release: RELEASE_TAG.to_string(),
        engine: engine.to_string(),
        files: vec![PackFile {
            name: "ggml-cuda.dll".to_string(),
            asset: "cuda-windows-x86_64-ggml-cuda.dll.gz".to_string(),
            sha256: "00".to_string(),
            size: 1,
            unpacked_size: 4,
        }],
    };
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(MANIFEST), serde_json::to_vec(&manifest).unwrap()).unwrap();
}

#[test]
fn an_unsigned_pack_is_unverified_never_installed() {
    let data = tempfile::tempdir().unwrap();
    assert_eq!(pack_state(data.path()), PackState::Absent);

    install(&data.path().join(PACK_DIR), &transcribe_cpp::version());
    assert_eq!(pack_state(data.path()), PackState::Unverified);
}

#[test]
fn a_pack_folder_without_a_manifest_is_absent() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join(PACK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ggml-cuda.dll"), b"partial").unwrap();

    assert_eq!(pack_state(data.path()), PackState::Absent);
}

#[test]
fn only_one_download_can_claim_the_pack() {
    let data = tempfile::tempdir().unwrap();
    let pack = CudaPack::new(data.path().to_path_buf(), false);
    let (first, _) = pack.claim().unwrap();
    assert!(pack.claim().is_none());
    let status = pack.status.read(|s| s.0.clone()).unwrap();
    assert_eq!(status.download_progress, Some(0));
    assert!(!status.verifying);

    let after = pack.complete();
    let completed = pack.status.read(|s| s.0.clone()).unwrap();
    assert_eq!(completed.attempt, first);
    assert_eq!(completed.download_progress, None);
    let (second, _) = pack.claim().unwrap();
    assert!(second > first);
    assert!(pack.status.committed().rev > after.rev);
}

#[test]
fn an_unsigned_staged_pack_cannot_replace_an_existing_pack() {
    let data = tempfile::tempdir().unwrap();
    install(&data.path().join(PACK_DIR), "0.0.0-old");
    install(&data.path().join(STAGING_DIR), &transcribe_cpp::version());
    assert_eq!(pack_state(data.path()), PackState::Unverified);

    install_staged(data.path()).unwrap();

    assert!(data.path().join(STAGING_DIR).exists());
    let retained: Manifest =
        serde_json::from_slice(&std::fs::read(data.path().join(PACK_DIR).join(MANIFEST)).unwrap())
            .unwrap();
    assert_eq!(retained.engine, "0.0.0-old");
}

#[cfg(windows)]
#[test]
fn a_pack_in_use_makes_way_at_once_and_is_deleted_once_free() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join(PACK_DIR);
    let load = || {
        install(&dir, &transcribe_cpp::version());
        let system = std::env::var("SystemRoot").unwrap();
        std::fs::copy(
            Path::new(&system).join("System32/version.dll"),
            dir.join("ggml-cuda.dll"),
        )
        .unwrap();
        // SAFETY: a system library with no load-time side effects.
        unsafe { libloading::Library::new(dir.join("ggml-cuda.dll")) }.unwrap()
    };
    let in_use = [load(), {
        remove(data.path()).unwrap();
        load()
    }];
    remove(data.path()).unwrap();
    assert_eq!(pack_state(data.path()), PackState::Absent);

    clear_retired(data.path());
    assert!(data.path().read_dir().unwrap().next().is_some());
    drop(in_use);
    clear_retired(data.path());
    assert!(data.path().read_dir().unwrap().next().is_none());
}

#[test]
fn remove_deletes_an_unloaded_pack_and_any_staged_download() {
    let data = tempfile::tempdir().unwrap();
    install(&data.path().join(PACK_DIR), &transcribe_cpp::version());
    install(&data.path().join(STAGING_DIR), &transcribe_cpp::version());

    remove(data.path()).unwrap();

    assert_eq!(pack_state(data.path()), PackState::Absent);
    assert!(!data.path().join(PACK_DIR).exists());
}

#[test]
fn only_gpus_the_pack_has_kernels_for_qualify() {
    assert!(
        meets_requirements((7, 5), MIN_DRIVER_CUDA),
        "RTX 20 / GTX 16"
    );
    assert!(meets_requirements((12, 0), MIN_DRIVER_CUDA), "RTX 50");
    assert!(
        !meets_requirements((6, 1), MIN_DRIVER_CUDA),
        "GTX 10 has no kernels in the pack"
    );
    assert!(
        !meets_requirements((7, 0), MIN_DRIVER_CUDA),
        "Volta predates sm_75"
    );
}

#[test]
fn a_driver_older_than_cuda_13_never_qualifies() {
    // CUDA 12.9 drivers (12090) cannot load the CUDA 13 runtime.
    assert!(!meets_requirements((8, 6), 12_090));
    assert!(meets_requirements((8, 6), 13_020));
}

#[test]
fn an_idle_download_reports_no_progress_and_ignores_cancel() {
    // The UI reads `None` as "no download running".
    let download = CudaPack::new(std::env::temp_dir(), false);
    download.check_pack();
    download.cancel();
    let status = download.status.read(|s| s.0.clone()).unwrap();
    assert_eq!(status.download_progress, None);
}
