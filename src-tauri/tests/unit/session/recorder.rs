use super::*;

/// A recording decoded by `worker`.
fn current(recorder: &Recorder, worker: impl FnOnce() + Send + 'static) -> Current {
    Current {
        take: Arc::new(Take::new(Arc::clone(&recorder.mic), Hints::default())),
        decoder: Decoder::Server {
            model: &crate::models::catalog::all()[0],
            answer: tauri::async_runtime::spawn_blocking(move || {
                worker();
                Err(String::new())
            }),
        },
        focus: None,
        pause_gap: 0,
    }
}

fn engine() -> EngineCache {
    EngineCache::new(std::env::temp_dir(), std::env::temp_dir())
}

#[test]
fn backend_owns_pause_resume_commit_and_finalizing_until_reset() {
    let recorder = Recorder::new();
    assert_eq!(recorder.status(), RecordingStatus::Idle);
    recorder.claim_start(Mode::Dictation).unwrap();
    assert!(matches!(
        recorder.claim_finish(Mode::PushToTalk),
        Err(RecordError::DictationRunning)
    ));
    *lock_recovering(&recorder.current) = Some(current(&recorder, || {}));
    recorder.pause().unwrap();
    let paused = recorder.snapshot(&engine());
    assert_eq!(paused.status, RecordingStatus::DictationPaused);
    recorder.mic.read(|audio| audio.extend([0.5]));
    recorder.resume().unwrap();
    let heard = recorder.mic.read(|audio| audio.len());
    let gap = lock_recovering(&recorder.current)
        .as_ref()
        .unwrap()
        .pause_gap;
    assert!(heard > 1, "resuming leaves silence where the pause was");
    assert_eq!(
        speaking_seconds(heard, gap, 1),
        Some(1.0),
        "the silence is not speaking time"
    );
    recorder.pause().unwrap();
    recorder.claim_finish(Mode::Dictation).unwrap();
    assert_eq!(recorder.status(), RecordingStatus::Processing);
    assert!(matches!(
        recorder.claim_start(Mode::PushToTalk),
        Err(RecordError::AlreadyRunning)
    ));
    assert!(matches!(
        recorder.claim_finish(Mode::Dictation),
        Err(RecordError::Finalizing)
    ));
    tauri::async_runtime::block_on(recorder.cancel(&engine()));
    assert_eq!(recorder.status(), RecordingStatus::Processing);
    recorder.reset();
    assert_eq!(recorder.status(), RecordingStatus::Idle);
}

#[test]
fn a_release_claims_push_to_talk_without_any_renderer_state() {
    let recorder = Recorder::new();
    recorder.claim_start(Mode::PushToTalk).unwrap();
    // No renderer reference or subscription participates in this transition.
    assert!(recorder.pause().is_err());
    recorder.claim_finish(Mode::PushToTalk).unwrap();
    assert_eq!(recorder.status(), RecordingStatus::Processing);
    recorder.reset();
    recorder.claim_start(Mode::PushToTalk).unwrap();
    tauri::async_runtime::block_on(recorder.cancel(&engine()));
    assert_eq!(recorder.status(), RecordingStatus::Idle);
}

#[test]
fn a_restart_hold_refuses_new_recordings_until_released() {
    let recorder = Recorder::new();
    assert!(recorder.hold_for_restart());
    assert!(matches!(
        recorder.claim_start(Mode::PushToTalk),
        Err(RecordError::Restarting)
    ));
    recorder.release_restart();
    recorder.claim_start(Mode::PushToTalk).unwrap();
}

#[test]
fn a_restart_cannot_hold_while_a_dictation_runs() {
    let recorder = Recorder::new();
    recorder.claim_start(Mode::Dictation).unwrap();
    assert!(!recorder.hold_for_restart());
    recorder.reset();
    recorder.claim_start(Mode::PushToTalk).unwrap();
}

#[test]
fn a_device_change_releases_the_mic_only_while_idle() {
    let recorder = Recorder::new();
    let deferred = || recorder.snapshot(&engine()).deferred;
    assert!(!recorder.release_mic_or_defer());
    assert_eq!(deferred(), []);

    recorder.claim_start(Mode::PushToTalk).unwrap();
    recorder.mic.arm();
    // The recording keeps its stream, and says so until it finishes.
    assert!(recorder.release_mic_or_defer());
    assert!(recorder.mic.is_armed());
    assert_eq!(deferred(), [RecordingInput::Microphone]);
    // A second change while waiting is not news.
    assert!(!recorder.release_mic_or_defer());

    recorder.mic.disarm();
    recorder.reset();
    assert_eq!(deferred(), []);
    assert!(!recorder.release_mic_or_defer());
}

#[test]
fn a_cancel_with_no_stream_worker_returns_at_once() {
    let recorder = Recorder::new();
    recorder.claim_start(Mode::PushToTalk).unwrap();
    let started = Instant::now();
    tauri::async_runtime::block_on(recorder.cancel(&engine()));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(recorder.status(), RecordingStatus::Idle);
}

#[test]
fn a_cancel_stays_busy_until_the_stream_worker_is_done() {
    let recorder = Recorder::new();
    recorder.claim_start(Mode::PushToTalk).unwrap();
    let worker = || std::thread::sleep(Duration::from_millis(200));
    *lock_recovering(&recorder.current) = Some(current(&recorder, worker));
    let started = Instant::now();
    tauri::async_runtime::block_on(recorder.cancel(&engine()));
    assert!(started.elapsed() >= Duration::from_millis(150));
    assert_eq!(recorder.status(), RecordingStatus::Idle);
}

#[test]
fn inputs_queued_during_finalization_cannot_start_a_delayed_recording() {
    let at = Instant::now();
    let request = Request {
        action: Action::Press,
        at,
        reply: None,
    };
    assert!(!request.stale(None));
    assert!(request.stale(Some(at)));
    assert!(request.stale(Some(at + Duration::from_secs(1))));
    assert!(!request.stale(Some(at.checked_sub(Duration::from_secs(1)).unwrap())));
}
