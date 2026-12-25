use super::with_dir;

const DIR: &str = r"C:\Apps\NexusVoice\bin";

#[test]
fn the_folder_comes_and_goes_and_the_rest_of_path_stays() {
    for path in ["", r"C:\Windows;%JAVA_HOME%\bin;", r"C:\Windows;;D:\tools\"] {
        let added = with_dir(path, DIR, true);
        assert!(added.starts_with(path) && added.ends_with(DIR), "{added}");
        assert_eq!(with_dir(&added, DIR, true), added);
        assert_eq!(with_dir(&added, DIR, false), path);
        assert_eq!(with_dir(path, DIR, false), path);
    }
    let by_hand = r"c:\apps\nexusvoice\BIN\;C:\Windows";
    assert_eq!(with_dir(by_hand, DIR, true), by_hand);
    assert_eq!(with_dir(by_hand, DIR, false), r"C:\Windows");
}
