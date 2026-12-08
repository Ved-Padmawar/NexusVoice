use super::*;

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
    recorder.pause().unwrap();
    assert!(recorder.capture.paused.load(Ordering::SeqCst));
    let paused = recorder.snapshot(&engine());
    assert_eq!(paused.status, RecordingStatus::DictationPaused);
    lock_recovering(&recorder.capture.audio).extend([0.5]);
    recorder.resume().unwrap();
    assert!(!recorder.capture.paused.load(Ordering::SeqCst));
    assert!(
        lock_recovering(&recorder.capture.audio).len() > 1,
        "resuming leaves silence where the pause was"
    );
    assert_eq!(
        recorder.speaking_seconds(lock_recovering(&recorder.capture.audio).len(), 1),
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
    recorder.capture.mic.arm();
    // The recording keeps its stream, and says so until it finishes.
    assert!(recorder.release_mic_or_defer());
    assert!(recorder.capture.mic.is_armed());
    assert_eq!(deferred(), [RecordingInput::Microphone]);
    // A second change while waiting is not news.
    assert!(!recorder.release_mic_or_defer());

    recorder.capture.mic.disarm();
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
    let done = Arc::clone(&recorder.capture.stream_done);
    *lock_recovering(&done.0) = false;
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        *lock_recovering(&done.0) = true;
        done.1.notify_all();
    });
    let started = Instant::now();
    tauri::async_runtime::block_on(recorder.cancel(&engine()));
    assert!(started.elapsed() >= Duration::from_millis(150));
    assert_eq!(recorder.status(), RecordingStatus::Idle);
    worker.join().unwrap();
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
