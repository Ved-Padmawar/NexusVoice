use super::{compact_silence, SilenceGate};

/// Voiced-sounding tone stack (fundamental + harmonics, syllable-rate envelope).
/// A pure sine reads as noise to the detector; harmonics make it score as speech.
pub fn voiced(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = i as f32 / 16_000.0;
            let env = (2.0 * std::f32::consts::PI * 4.0 * t).sin().abs();
            let tone = (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.5
                + (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.3
                + (2.0 * std::f32::consts::PI * 880.0 * t).sin() * 0.2;
            tone * env * 0.6
        })
        .collect()
}

/// Speech, a long pause, speech, then trailing silence.
fn dictation() -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let (first, last) = (voiced(16_000), voiced(16_000));
    let mut audio = first.clone();
    audio.extend(vec![0.0; 3 * 16_000]);
    audio.extend(&last);
    audio.extend(vec![0.0; 16_000 + 100]);
    (audio, first, last)
}

#[test]
fn a_long_pause_shrinks_and_the_speech_around_it_survives() {
    let (audio, first, last) = dictation();
    let compact = compact_silence(&audio);
    assert!(
        compact.len() + 2 * 16_000 < audio.len(),
        "pauses kept: {} of {} samples",
        compact.len(),
        audio.len()
    );
    assert!(compact.starts_with(&first));
    let at = compact
        .windows(last.len())
        .position(|w| w == last.as_slice());
    assert!(at.is_some(), "the speech after the pause was cut");
}

#[test]
fn audio_gated_in_pieces_matches_the_whole_buffer() {
    let (audio, ..) = dictation();
    let mut gate = SilenceGate::default();
    // Pieces that never line up with frames, as the mic delivers them.
    let mut pieced: Vec<f32> = audio.chunks(3_203).flat_map(|p| gate.push(p)).collect();
    pieced.extend(gate.finish());
    assert_eq!(pieced, compact_silence(&audio));
}
