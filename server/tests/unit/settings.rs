use super::*;

#[test]
fn a_restart_keeps_the_api_key_and_model() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings::open(dir.path()).unwrap();
    assert_eq!(settings.api_key().len(), KEY_BYTES * 2);
    settings.set_model(Some("whisper-tiny")).unwrap();

    let reopened = Settings::open(dir.path()).unwrap();
    assert_eq!(reopened.api_key(), settings.api_key());
    assert_eq!(reopened.model().as_deref(), Some("whisper-tiny"));
}

#[test]
fn a_damaged_file_stops_the_start_instead_of_changing_the_key() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), b"{").unwrap();

    assert!(Settings::open(dir.path()).is_err());
    assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{");
}
