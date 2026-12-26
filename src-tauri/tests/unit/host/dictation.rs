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
    let listening = Listening {
        audio: &audio,
        interrupted: &|| false,
    };
    let Next::Audio(heard) = listening.next(0, &|_| true) else {
        panic!("the audio is ready");
    };
    assert_eq!(heard.len(), 3 * FRAME);
}

#[test]
fn a_waiting_decoder_gets_the_tail_when_the_audio_ends_unless_it_gives_way() {
    let audio = Arc::new(Audio::default());
    audio.push(&[0.5; 10]).unwrap();
    // Never ready, so only giving way or the end can stop the wait.
    let interrupted = Listening {
        audio: &audio,
        interrupted: &|| true,
    };
    assert!(interrupted.whole().is_none());

    let speaker = Arc::clone(&audio);
    let ending = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        speaker.finish();
    });
    let listening = Listening {
        audio: &audio,
        interrupted: &|| false,
    };
    assert_eq!(listening.whole().unwrap().len(), 10);
    let Next::Ended(tail) = listening.next(4, &|_| false) else {
        panic!("the audio ended");
    };
    assert_eq!(tail.len(), 6);
    ending.join().unwrap();
}
