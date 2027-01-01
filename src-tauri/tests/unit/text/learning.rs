use super::*;

fn taught(was: &str, now: &str) -> Option<(String, String)> {
    lesson(&Edit {
        was: was.to_string(),
        now: now.to_string(),
        ..Edit::default()
    })
    .map(|lesson| (lesson.term, lesson.replacement))
}

fn edited(before: &str, pasted: Range<usize>, after: &str) -> Vec<(String, String)> {
    edits(&words(before), &pasted, &words(after))
        .unwrap_or_default()
        .into_iter()
        .map(|edit| (edit.was, edit.now))
        .collect()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

#[test]
fn a_misheard_name_is_learned() {
    for (was, now) in [
        ("cooper netties", "Kubernetes"),
        ("vercell", "Vercel"),
        ("kudlo", "Kudlow"),
        ("Torai", "Tauri"),
        ("github", "GitHub"),
        ("type script", "TypeScript"),
        ("Razor Pay", "Razorpay"),
        ("lazlo barini", "Laszlo Birinyi"),
    ] {
        assert_eq!(taught(was, now), Some(pair(was, now)), "{was}");
    }
}

#[test]
fn a_name_heard_as_an_everyday_word_is_learned_with_its_neighbour() {
    let phrase = |before: &str, after: &str| {
        let before = words(before);
        let edits = edits(&before, &(0..before.len()), &words(after)).unwrap();
        lesson(&edits[0]).map(|lesson| (lesson.term, lesson.replacement))
    };
    for (before, after, learned) in [
        (
            "I use cloud code daily",
            "I use Claude code daily",
            Some(pair("cloud code", "Claude code")),
        ),
        (
            "I use cloud code daily",
            "I use Claude Code daily",
            Some(pair("cloud code", "Claude Code")),
        ),
        (
            "then I asked cloud",
            "then I asked Claude",
            Some(pair("asked cloud", "asked Claude")),
        ),
        // Alone, it would change every "the cloud".
        ("it is in the cloud", "it is in the Claude", None),
    ] {
        assert_eq!(phrase(before, after), learned, "{before} → {after}");
    }
    assert_eq!(taught("cloud", "Claude"), None);
}

#[test]
fn a_second_thought_teaches_nothing() {
    for (was, now) in [
        ("Monday", "Tuesday"),
        ("their", "there"),
        ("London", "Lund"),
        ("Korea", "Korean"),
        ("UAV", "UAVs"),
        ("start", "START"),
        ("december", "December"),
        ("a lot", "alot"),
        ("A lot", "Alot"),
        ("t all", "Tyee Hall"),
        ("securi ty", "Securi Ty"),
        ("Postgres", "MongoDB"),
        ("in Vercell", "on Vercel"),
        ("gpt4", "GPT-4"),
    ] {
        assert_eq!(taught(was, now), None, "{was} → {now}");
    }
}

#[test]
fn only_replaced_words_of_an_english_transcript_count() {
    let before = "hello there we ship to vercell today goodbye";
    assert_eq!(
        edited(before, 2..7, "hi there we ship to Vercel right now today"),
        [pair("vercell", "Vercel")]
    );
    assert_eq!(
        edited(
            before,
            2..7,
            "hello there we, ship to Vercel, today goodbye"
        ),
        [pair("vercell", "Vercel")]
    );
    // The editor curled an apostrophe, and the user wrote on.
    assert_eq!(
        edited(
            "don't ask cloud",
            0..3,
            "don\u{2019}t ask Claude to fix the tests"
        ),
        [pair("cloud", "Claude")]
    );
    // Written anew, and in a language whose words all look like names.
    assert_eq!(edited(before, 2..7, "hello there he said no goodbye"), []);
    let german = "wir schicken das morgen an Vercell weiter";
    assert_eq!(
        edited(german, 0..7, "wir schicken das morgen an Vercel weiter"),
        []
    );
}
