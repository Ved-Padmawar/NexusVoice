use super::*;

#[test]
fn deadlines_scale_with_the_audio_above_a_floor() {
    let gpu = Deadlines::for_device(true);
    assert_eq!(gpu.audio(0), gpu.call_floor);
    assert_eq!(gpu.audio(16_000 / 2), gpu.call_floor);
    assert_eq!(gpu.audio(16_000 * 5), Duration::from_secs(50));
    assert_eq!(gpu.run(16_000), gpu.run_floor);
    assert_eq!(gpu.run(16_000 * 10), Duration::from_secs(100));

    let cpu = Deadlines::for_device(false);
    assert_eq!(cpu.audio(16_000 * 10), Duration::from_secs(200));
    assert_eq!(cpu.run(16_000 * 60), Duration::from_mins(20));

    assert_eq!(ms_to_samples(1500), 24_000);
    assert_eq!(ms_to_samples(-5), 0);

    // A CPU deadline is never stricter than a GPU one.
    for secs in [0, 1, 5, 30, 120, 600] {
        assert!(cpu.audio(secs * 16_000) >= gpu.audio(secs * 16_000));
        assert!(cpu.run(secs * 16_000) >= gpu.run(secs * 16_000));
    }
}

#[test]
fn an_interrupt_stops_a_provisional_pass_but_never_the_final_one() {
    let shared = Shared::default();
    let (provisional, last) = (shared.provisional_mark(), shared.mark());

    shared.interrupt();
    assert!(shared.interrupted_since(provisional));
    assert!(!shared.interrupted_since(last));
    assert!(!shared.cancelled_since(provisional), "the worker lives on");
    assert!(!shared.interrupted_since(shared.provisional_mark()));

    shared.cancel();
    assert!(shared.cancelled_since(provisional) && shared.cancelled_since(last));
}
