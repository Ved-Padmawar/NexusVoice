use super::*;

/// What is left of `line`, whose words the model marked: `~` a filler, `>` a
/// restart, `!` a correction.
fn kept(line: &str, vocabulary: &[&str]) -> String {
    let (mut actions, words): (Vec<_>, Vec<_>) = line
        .split(' ')
        .map(|word| match word.split_at(1) {
            ("~", word) => (Action::Filler, word),
            (">", word) => (Action::Restart, word),
            ("!", word) => (Action::Correction, word),
            _ => (Action::Keep, word),
        })
        .unzip();
    let vocabulary: Vec<String> = vocabulary.iter().map(ToString::to_string).collect();
    enforce(&words, &mut actions, &Protected::new(&vocabulary));
    let left = words.iter().zip(&actions).filter(|(_, a)| !a.deletes());
    left.map(|(word, _)| *word).collect::<Vec<_>>().join(" ")
}

#[test]
fn words_the_sentence_needs_are_put_back() {
    for (marked, left) in [
        // Negations, numbers and technical words carry meaning.
        ("do ~not go", "do not go"),
        ("send ~42 of them", "send 42 of them"),
        ("open ~settings.json now", "open settings.json now"),
        // The model takes a real word along with the repeat.
        (">Use >the the hook", "Use the hook"),
        ("~I ~mean every word", "I mean every word"),
        ("what ~I ~mean, though", "what I mean, though"),
        ("I was ~like, wait", "I was like, wait"),
        ("you really ~like it", "you really like it"),
        ("all >that, that works", "all that, that works"),
        // The end of a sentence.
        ("we !stop. !No, go on", "we stop. No, go on"),
        ("~Um.", "Um."),
    ] {
        assert_eq!(kept(marked, &[]), left, "{marked}");
    }
    assert_eq!(kept("ask ~Uma now", &["Uma Li"]), "ask Uma now");
}

#[test]
fn fillers_repeats_and_replaced_words_still_go() {
    for (marked, left) in [
        ("~um, ~I ~mean, go", "go"),
        (">can't >we ~uh can't we go", "can't we go"),
        ("we >can't, can't go", "we can't go"),
        ("then >we >need- we need it", "then we need it"),
        (">I, >I >don't, I don't know", "I don't know"),
        ("at !15, !sorry, 20 apples", "at 20 apples"),
        ("at !3, !no, !wait, four", "at four"),
        ("ask !John, !sorry, Jane", "ask Jane"),
    ] {
        assert_eq!(kept(marked, &[]), left, "{marked}");
    }
}
