use super::*;

const ERROR_NOTICES: &str = "crates/kchess-ui-app/src/notifications.rs";

fn passing_errors(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if path == ERROR_NOTICES {
            continue;
        }
        for (index, line) in text.lines().enumerate() {
            if line.contains("Notification::error(") {
                found.push(format!(
                    "{path}:{}: an error toast vanishes after five seconds and is kept nowhere; \
                     show it with `kchess_ui_app::notifications::error` ({ERROR_NOTICES})",
                    index + 1
                ));
            }
        }
    }
    found
}

#[test]
fn every_error_notice_stays_and_is_kept() {
    let mut files = Vec::new();
    for dir in ["crates", "apps"] {
        sources_under(&root(), dir, &mut files).unwrap();
    }
    let found = passing_errors(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn an_error_toast_elsewhere_is_named_with_its_line() {
    let files = [
        file(ERROR_NOTICES, "    Notification::error(message)\n"),
        file(
            "crates/kchess-page-x/src/x.rs",
            "fn a() {}\nwindow.push_notification(Notification::error(cause), cx);\n",
        ),
    ];
    assert_eq!(passing_errors(&files).len(), 1);
    assert!(passing_errors(&files)[0].starts_with("crates/kchess-page-x/src/x.rs:2:"));
}
