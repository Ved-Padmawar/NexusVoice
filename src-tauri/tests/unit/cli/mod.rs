use super::{parse, Command, Request};

#[test]
fn commands_are_told_from_the_apps_own_flags_and_from_typos() {
    let serve = |model: Option<&str>, background| {
        Some(Ok(Command::Ask(Request::Serve {
            model: model.map(str::to_string),
            background,
            started: false,
        })))
    };
    assert_eq!(parse(&["serve"]), serve(None, false));
    assert_eq!(
        parse(&["serve", "--background", "--model", "Whisper Tiny"]),
        serve(Some("Whisper Tiny"), true)
    );
    assert_eq!(
        parse(&["serve", "stop"]),
        Some(Ok(Command::Ask(Request::StopServing)))
    );
    assert_eq!(parse(&["--help"]), Some(Ok(Command::Help)));

    for opens_the_app in [&[][..], &["--background"], &["--toggle-dictation"]] {
        assert_eq!(parse(opens_the_app), None);
    }
    for typo in [
        &["serv"][..],
        &["model"],
        &["serve", "--model"],
        &["serve", "now"],
    ] {
        assert!(matches!(parse(typo), Some(Err(_))), "{typo:?}");
    }
}
