use super::*;

fn run_request() -> Request {
    Request::Run {
        options: RunOptions::default(),
    }
}

#[test]
fn a_message_and_its_audio_round_trip() {
    let mut buf = Vec::new();
    let pcm = [0.0f32, -1.0, 0.5, f32::MIN_POSITIVE];
    write_message(&mut buf, &run_request(), Some(&pcm)).unwrap();

    let (request, got): (Request, Vec<f32>) = read_message(&mut buf.as_slice()).unwrap().unwrap();

    assert!(matches!(request, Request::Run { .. }));
    assert_eq!(got, pcm);
}

#[test]
fn only_an_eof_between_frames_is_a_clean_end() {
    let empty: &[u8] = &[];
    assert!(read_message::<Request>(&mut &*empty).unwrap().is_none());

    let mut buf = Vec::new();
    write_message(&mut buf, &run_request(), Some(&[0.5f32; 8])).unwrap();
    // Cut inside the length prefix, the JSON, the PCM length and the PCM.
    for cut in [1, 3, 6, buf.len() - 34, buf.len() - 1] {
        let partial = &buf[..cut];
        let err = read_message::<Request>(&mut &*partial).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof, "cut at {cut}");
    }
}

#[test]
fn diarized_segments_survive_a_missing_confidence() {
    // The engine reports an unavailable confidence as NaN, which only
    // round-trips through `null`.
    let response = Response::Diarized {
        segments: vec![SpeakerSegment {
            t0_ms: 0,
            t1_ms: 1_500,
            speaker_id: 2,
            p: f32::NAN,
        }],
    };
    let mut buf = Vec::new();
    write_message(&mut buf, &response, None).unwrap();

    let (read, _): (Response, Vec<f32>) = read_message(&mut buf.as_slice()).unwrap().unwrap();

    let Response::Diarized { segments } = read else {
        panic!("expected Diarized, got {read:?}");
    };
    assert_eq!((segments[0].t1_ms, segments[0].speaker_id), (1_500, 2));
    assert!(segments[0].p.is_nan());
}
