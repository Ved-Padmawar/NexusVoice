use super::Trigger;

#[test]
fn only_dictation_flags_are_triggers() {
    for (flag, trigger) in [
        ("--toggle-dictation", Some(Trigger::Toggle)),
        ("--commit-dictation", Some(Trigger::Commit)),
        ("--cancel-dictation", Some(Trigger::Cancel)),
        ("--nope", None),
        ("", None),
    ] {
        assert_eq!(Trigger::from_arg(flag), trigger, "{flag}");
    }
}
