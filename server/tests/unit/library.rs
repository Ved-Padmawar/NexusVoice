use super::*;

const MODEL: &str = "whisper-tiny";

fn open(dir: &std::path::Path) -> Arc<Library> {
    Library::open(dir.to_path_buf(), Settings::open(dir).unwrap()).unwrap()
}

fn status(library: &Library) -> ModelStatus {
    let state = library.state.borrow();
    let model = state.models.iter().find(|m| m.id == MODEL).unwrap();
    model.status.clone()
}

#[tokio::test]
async fn a_model_that_is_not_downloaded_cannot_be_selected() {
    let dir = tempfile::tempdir().unwrap();
    let library = open(dir.path());

    assert!(library.select(MODEL).is_err());
    assert!(library.select("no-such-model").is_err());
    assert_eq!(library.watch().borrow().selected, None);
}

#[tokio::test]
async fn deleting_the_selected_model_leaves_none_selected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("models")
        .join(&find(MODEL).unwrap().filename);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"model").unwrap();
    Settings::open(dir.path())
        .unwrap()
        .set_model(Some(MODEL))
        .unwrap();
    let library = open(dir.path());
    assert_eq!(status(&library), ModelStatus::Downloaded);

    library.delete(MODEL).await.unwrap();

    assert!(!file.exists());
    assert_eq!(status(&library), ModelStatus::Absent);
    assert_eq!(library.watch().borrow().selected, None);
    assert_eq!(Settings::open(dir.path()).unwrap().model(), None);
}
