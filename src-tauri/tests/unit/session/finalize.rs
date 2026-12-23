//! When a dictation is decoded again, and which of the two texts is kept.

use super::*;

type Decode = Result<FinalText, &'static str>;

fn whole(text: &str) -> FinalText {
    FinalText {
        text: text.to_string(),
        complete: true,
    }
}

fn cut_short(text: &str) -> FinalText {
    FinalText {
        complete: false,
        ..whole(text)
    }
}

#[test]
fn only_a_failed_decode_is_tried_again() {
    let retried = |first: Decode, speech: bool| {
        let mut ran = false;
        let _ = or_retry(
            first,
            || speech,
            || {
                ran = true;
                Ok(whole("again"))
            },
        );
        ran
    };

    assert!(!retried(Ok(whole("hello")), true));
    assert!(
        !retried(Ok(whole("um")), true),
        "a filler is a transcript too"
    );
    assert!(!retried(Ok(whole("")), false), "silence did not fail");
    assert!(retried(Ok(whole("")), true));
    assert!(retried(Ok(cut_short("hel")), true));
    assert!(retried(Err(AUDIO_FAILED), true));
}

#[test]
fn a_retry_never_costs_text_the_first_decode_found() {
    let kept = |first: Decode, retry: Decode| {
        or_retry(first, || true, || retry).map(|kept| (kept.text, kept.complete))
    };
    let text = |text: &str, complete| Ok((text.to_string(), complete));

    assert_eq!(
        kept(Ok(cut_short("a b")), Ok(whole("a b c"))),
        text("a b c", true)
    );
    assert_eq!(
        kept(Ok(cut_short("a b")), Ok(cut_short("a"))),
        text("a b", false)
    );
    assert_eq!(
        kept(Ok(cut_short("a b")), Ok(whole(""))),
        text("a b", false)
    );
    assert_eq!(
        kept(Ok(cut_short("a b")), Err(AUDIO_FAILED)),
        text("a b", false)
    );
    assert_eq!(
        kept(Ok(cut_short("")), Ok(cut_short("a"))),
        text("a", false)
    );
    assert_eq!(kept(Err(AUDIO_FAILED), Ok(whole("a"))), text("a", true));
    assert_eq!(
        kept(Err(AUDIO_FAILED), Err(ENGINE_FAILED)),
        Err(ENGINE_FAILED)
    );
}
