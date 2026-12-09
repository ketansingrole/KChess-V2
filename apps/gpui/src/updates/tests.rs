//! The `Updates` entity as Settings drives it, in the tests' app, and the release key the app
//! carries. What an update is, fetched, checked and installed, is tested in `kchess-updater`.

#[test]
fn the_release_key_file_holds_one_key_or_none() {
    let committed = include_str!("../../update-key.pub");
    let has_key_line = committed
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
    assert_eq!(super::update_key().is_some(), has_key_line);
}
