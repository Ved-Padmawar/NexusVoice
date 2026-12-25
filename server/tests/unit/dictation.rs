use opusic_c::{Application, Encoder};

use super::*;

const FRAME: usize = 320;

#[test]
fn packets_become_audio_and_bad_ones_are_refused() {
    let audio = Arc::new(Audio::default());
    let mut microphone = Microphone::new(Arc::clone(&audio)).unwrap();
    let mut opus = Encoder::new(Channels::Mono, SampleRate::Hz16000, Application::Voip).unwrap();
    let mut packet = [0u8; 1500];
    for _ in 0..3 {
        let len = opus
            .encode_float_to_slice(&[0.1; FRAME], &mut packet)
            .unwrap();
        microphone.push(&packet[..len]).unwrap();
    }

    assert!(microphone.push(&[]).is_err());
    assert!(microphone.push(&[0xff; 3]).is_err());
    assert_eq!(audio.take().len(), 3 * FRAME);
}

#[test]
fn a_waiting_decoder_gets_the_tail_when_the_audio_ends() {
    let audio = Arc::new(Audio::default());
    audio.push(&[0.5; 10]).unwrap();
    let speaker = Arc::clone(&audio);
    let ending = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        speaker.finish();
    });

    // Never ready, so only the end can wake it.
    let (tail, ended) = audio.next(4, |_| false);

    assert_eq!((tail.len(), ended), (6, true));
    ending.join().unwrap();
}
