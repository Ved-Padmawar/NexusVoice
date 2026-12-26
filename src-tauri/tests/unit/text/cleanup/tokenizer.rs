use super::*;

/// Knows every byte, "he", "hel", "lo" and "hello".
fn tiny() -> Tokenizer {
    let mut vocab: serde_json::Map<String, serde_json::Value> = byte_chars()
        .enumerate()
        .map(|(id, stand_in)| (stand_in.to_string(), id.into()))
        .collect();
    for (id, token) in (256..).zip(["he", "hel", "lo", "hello"]) {
        vocab.insert(token.into(), id.into());
    }
    let json = serde_json::json!({
        "added_tokens": [
            {"id": 260, "content": "[CLS]"},
            {"id": 261, "content": "[SEP]"},
            {"id": 262, "content": "<style>"},
        ],
        "model": {
            "vocab": vocab,
            "merges": [["h", "e"], ["he", "l"], ["l", "o"], ["hel", "lo"]],
        },
    });
    Tokenizer::parse(json.to_string().as_bytes()).unwrap()
}

#[test]
fn a_word_merges_by_rank_and_splits_as_in_training() {
    let tokenizer = tiny();
    assert_eq!(tokenizer.encode("hello"), [259]);
    assert_eq!(tokenizer.encode("helo"), [257, i64::from(b'o')]);
    assert_eq!(
        tokenizer.encode("hello's,"),
        [259, i64::from(b'\''), i64::from(b's'), i64::from(b',')]
    );
    assert_eq!(tokenizer.encode("lo -").len(), 3, "the space is read too");
    assert_eq!(tokenizer.encode("e\u{301}"), [0xC3, 0xA9], "composed first");
}

#[test]
fn a_long_line_is_read_in_overlapping_windows_of_whole_words() {
    let words = ["hello", "helo", "lo", "helohelohelo"].map(String::from);
    let windows = tiny().windows(&words, &["<style>"], 6, 1).unwrap();
    let read: Vec<_> = windows
        .iter()
        .map(|window| (window.words.clone(), window.ids.as_slice()))
        .collect();
    let o = i64::from(b'o');
    assert_eq!(
        read,
        [
            (0..2, [260, 262, 259, 257, o, 261].as_slice()),
            (1..3, &[260, 262, 257, o, 258, 261]),
            (2..3, &[260, 262, 258, 261]),
            // Longer than a window, so cut to fit one.
            (3..4, &[260, 262, 257, o, 257, 261]),
        ]
    );
    assert_eq!(windows[1].starts, [2, 4]);
}
