use super::*;

#[test]
fn a_recording_comes_back_at_its_length_and_level() {
    let tone: Vec<f32> = (0..SAMPLE_RATE as usize)
        .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin() * 0.5)
        .collect();

    let decoded = decode(&encode(&tone).unwrap()).unwrap();

    assert_eq!(decoded.len(), tone.len());
    assert!(tone.iter().zip(&decoded).all(|(a, b)| (a - b).abs() < 1e-3));
}

#[test]
fn a_recording_cut_off_mid_write_still_plays_what_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meeting.wav");
    let mut file = Appender::create(&path).unwrap();
    file.append(&[0.25; 1_600]).unwrap();
    file.append(&[-0.5; 800]).unwrap();

    // Read while the writer is still open, as after a crash.
    assert_eq!(samples_in(&path).unwrap(), 2_400);
    assert_eq!(decode(&std::fs::read(&path).unwrap()).unwrap().len(), 2_400);
    assert_eq!(file.finish().unwrap(), 2_400);
}
