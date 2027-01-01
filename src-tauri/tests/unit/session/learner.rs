use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn pasted(field: &str, transcript: &str) -> (Seen, Instant) {
    let at = Instant::now();
    let seen = Seen::new(words(field), &words(transcript), at).expect("pasted");
    (seen, at)
}

#[test]
fn a_correction_counts_once_the_user_leaves_it_or_sends_it() {
    let heard = "We ship it to vercell today";
    let fixed = "We ship it to Vercel today";
    for (heard, fixed, after) in [
        (heard, fixed, fixed),
        (heard, fixed, ""),
        (heard, fixed, "Message the team"),
        ("vercell", "Vercel", "Message the team"),
    ] {
        let (mut seen, at) = pasted(&format!("Hi all. {heard}"), heard);
        let fixed = words(&format!("Hi all. {fixed}"));
        assert!(seen.look(&fixed, at + SECOND));
        assert!(seen.look(&fixed, at + 2 * SECOND));
        let after = if after.starts_with("We") {
            fixed
        } else {
            words(after)
        };
        assert!(!seen.look(&after, at + 62 * SECOND), "{heard} → {after:?}");
        let edits = seen.take_edits();
        assert_eq!(edits.len(), 1, "{heard} → {after:?}");
        assert_eq!(edits[0].now, "Vercel");
        assert_eq!(seen.take_edits(), [], "only once");
    }
}

#[test]
fn a_word_still_being_typed_is_not_a_correction() {
    let (mut seen, at) = pasted("we run cooper netties here", "we run cooper netties here");
    assert!(seen.look(&words("we run Kubernet here"), at + SECOND));
    assert!(!seen.look(&[], at + 2 * SECOND));
    assert_eq!(seen.take_edits(), []);
}

#[test]
fn text_changing_around_the_transcript_does_not_hold_up_a_correction() {
    let (mut seen, at) = pasted("$ ask cloud", "ask cloud");
    assert!(seen.look(&words("$ ask Claude"), at + SECOND));
    let changed_at = seen.changed_at;
    let mut more = String::from("$ ask Claude");
    for second in 2..8 {
        more.push_str(" working");
        assert!(seen.look(&words(&more), at + second * SECOND));
    }
    assert_eq!(seen.changed_at, changed_at);
    assert_eq!(seen.take_edits()[0].now, "Claude");
}
