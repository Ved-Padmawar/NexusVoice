use std::sync::atomic::Ordering;

use super::{collapse_devices, grant_arm, InputDevice, MicStream};

fn entry(id: &str, name: &str) -> (String, String) {
    (id.to_string(), name.to_string())
}

fn ids(list: &[InputDevice]) -> Vec<&str> {
    list.iter().map(|d| d.id.as_str()).collect()
}

#[test]
fn a_shared_name_merges_only_where_it_means_one_mic() {
    // Two identical USB mics share a name; only the id tells them apart.
    let twins = vec![entry("wasapi:a", "USB Mic"), entry("wasapi:b", "USB Mic")];
    let out = collapse_devices(twins, Some(entry("wasapi:b", "USB Mic")), false);
    assert_eq!(ids(&out), ["wasapi:a", "wasapi:b"]);
    assert!(!out[0].is_default && out[1].is_default);

    // ALSA lists one mic under several PCM ids; the default may be any alias.
    let aliases = vec![
        entry("alsa:hw:1,0", "USB Mic"),
        entry("alsa:plughw:1,0", "USB Mic"),
        entry("alsa:hw:0,0", "Built-in"),
    ];
    let out = collapse_devices(aliases, Some(entry("alsa:plughw:1,0", "USB Mic")), true);
    assert_eq!(ids(&out), ["alsa:hw:1,0", "alsa:hw:0,0"]);
    assert!(out[0].is_default && !out[1].is_default);
}

#[test]
fn fails_open_to_default_when_empty() {
    // Enumeration returned nothing, but a default exists — surface it so the
    // picker is never empty and recording still works.
    let out = collapse_devices(Vec::new(), Some(entry("wasapi:d", "Default Input")), false);
    assert_eq!(ids(&out), ["wasapi:d"]);
    assert!(out[0].is_default);

    // No devices and no default: an empty list is correct.
    assert!(collapse_devices(Vec::new(), None, false).is_empty());
}

// ── Sample conversion ──────────────────────────────────────────────────
// cpal hands us whatever format the device uses. A wrong conversion does not
// fail — it quietly distorts the audio and degrades every transcription.

use super::ToF32;

#[test]
fn i16_samples_scale_to_plus_minus_one() {
    assert_eq!(0i16.to_f32(), 0.0, "signed silence is zero");
    assert_eq!(i16::MAX.to_f32(), 1.0);
    assert!((0.5 - 16_383i16.to_f32()).abs() < 1e-3);
    // i16::MIN is one step past -1.0 by construction; it must not wrap positive.
    assert!(i16::MIN.to_f32() < 0.0);
    assert!((i16::MIN.to_f32() + 1.0).abs() < 1e-3);
}

#[test]
fn u16_samples_are_centred_before_scaling() {
    // Unsigned PCM puts silence at the midpoint, not at 0. Skipping the shift
    // would make every recording a full-scale DC offset.
    assert!(
        (u16::MAX / 2).to_f32().abs() < 1e-3,
        "unsigned silence must map to ~0, got {}",
        (u16::MAX / 2).to_f32()
    );
    assert_eq!(u16::MAX.to_f32(), 1.0);
    assert_eq!(0u16.to_f32(), -1.0);
}

#[test]
fn every_sample_format_stays_within_range() {
    // i16::MIN is the one exception: dividing by i16::MAX puts it a single step
    // past -1.0 (-1.0000305). `preprocess::to_16k` clamps it, so the overshoot
    // never reaches the model — but it must stay within that one step, and
    // must never wrap to a positive value.
    for raw in [0i16, 1, -1, i16::MAX, i16::MIN, 12_345, -12_345] {
        let v = raw.to_f32();
        assert!((-1.001..=1.0).contains(&v), "i16 {raw} -> {v}");
        assert_eq!(v < 0.0, raw < 0, "i16 {raw} flipped sign to {v}");
    }
    for raw in [0u16, 1, u16::MAX, u16::MAX / 2, 40_000] {
        let v = raw.to_f32();
        assert!((-1.0..=1.0).contains(&v), "u16 {raw} -> {v}");
    }
}

#[test]
fn a_new_recording_ignores_the_old_stream_until_its_device_is_open() {
    let mic = MicStream::new();
    mic.arm();
    // The supervisor may still be swapping a stale "Default" device.
    assert!(!mic.shared.captures());
    assert!(mic.is_armed());
    grant_arm(&mic.shared);
    assert!(mic.shared.captures());

    mic.pause();
    assert!(!mic.shared.captures());
    assert!(mic.is_armed(), "a paused recording keeps its device");
    mic.resume();
    assert!(mic.shared.captures());
}

#[test]
fn a_disarm_while_the_device_opens_stays_disarmed() {
    let mic = MicStream::new();
    mic.arm();
    mic.disarm();
    grant_arm(&mic.shared);
    assert!(!mic.is_armed());
    assert!(!mic.shared.captures());
}

#[test]
fn a_paused_stream_that_fails_to_resume_does_not_fail_the_recording() {
    let mic = MicStream::new();
    mic.arm();
    mic.shared.resuming.store(true, Ordering::SeqCst);
    mic.shared
        .stream_died("device unplugged while paused".into());
    // A fresh stream takes over, so the start keeps waiting for its sound.
    assert!(mic.is_dead());
    assert!(!*mic.ready_signal().0.lock().unwrap());
    assert!(mic.take_error().is_none());

    mic.shared.resuming.store(false, Ordering::SeqCst);
    mic.shared.stream_died("device unplugged".into());
    assert!(*mic.ready_signal().0.lock().unwrap());
    assert!(mic.take_error().is_some());
}
