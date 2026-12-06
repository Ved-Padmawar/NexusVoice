use super::Trigger;

#[test]
fn parses_known_flags() {
    assert_eq!(
        Trigger::from_arg("--toggle-dictation"),
        Some(Trigger::Toggle)
    );
    assert_eq!(
        Trigger::from_arg("--commit-dictation"),
        Some(Trigger::Commit)
    );
    assert_eq!(
        Trigger::from_arg("--cancel-dictation"),
        Some(Trigger::Cancel)
    );
}

#[test]
fn ignores_unknown_flags() {
    assert_eq!(Trigger::from_arg("--nope"), None);
    assert_eq!(Trigger::from_arg(""), None);
}
