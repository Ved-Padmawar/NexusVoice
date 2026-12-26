use super::*;

/// A server with an open connection, and what the app sends on it.
fn connected() -> (Server, async_mpsc::UnboundedReceiver<Frame>) {
    let server = Server::new();
    let (outbox, sent) = async_mpsc::unbounded_channel();
    *lock_recovering(&server.connection) = Some(Connection {
        outbox,
        dictations: HashMap::new(),
        requests: HashMap::new(),
    });
    (server, sent)
}

#[test]
fn a_dictation_is_sent_whole_and_answered_or_reported_lost() {
    let (server, mut sent) = connected();
    let hints = Hints {
        language: Some("en".into()),
        vocabulary: vec!["Zoom".into()],
    };
    let mut dictation = server.start(&hints, true).unwrap();
    // Two and a half 20 ms frames: the tail must go out too.
    dictation.push(&[0.1; 800]).unwrap();
    let id = server.next_id.load(Ordering::Relaxed) - 1;
    for (kept, committed) in [(0, "One"), (3, " two"), (0, "Won")] {
        let connection = lock_recovering(&server.connection);
        let partial = Heard::Partial {
            kept,
            committed: committed.into(),
            tentative: "?".into(),
        };
        connection.as_ref().unwrap().dictations[&id]
            .send(partial)
            .unwrap();
        drop(connection);
        if kept > 0 {
            assert_eq!(dictation.partial(), Some(("One two".into(), "?".into())));
        }
    }
    assert_eq!(dictation.partial(), Some(("Won".into(), "?".into())));
    let outcome = Outcome {
        text: "hello".into(),
        complete: true,
        heard_speech: false,
        language: Some("en".into()),
        hinted: true,
    };
    server.answer(id, Ok(outcome.clone()));
    assert_eq!(dictation.finish(|| false), Ok(outcome));

    let start = ClientMessage::Start {
        id,
        hints,
        live: true,
    };
    assert_eq!(sent.try_recv().unwrap(), frame_of(&start));
    for _ in 0..3 {
        let Ok(Frame::Binary(packet)) = sent.try_recv() else {
            panic!("expected audio");
        };
        assert_eq!(packet[..4], id.to_le_bytes());
        assert!(packet.len() > 4);
    }
    assert_eq!(
        sent.try_recv().unwrap(),
        frame_of(&ClientMessage::Finish { id })
    );
    assert!(sent.try_recv().is_err(), "an answered dictation is over");

    let dictation = server.start(&Hints::default(), true).unwrap();
    *lock_recovering(&server.connection) = None;
    assert_eq!(dictation.finish(|| false), Err(LOST.to_string()));
}
