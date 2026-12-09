//! Settings in the whole app: changes saved to the profile and kept across launches, the dialog
//! Settings opens in, ⌘K's rows, Undo's notice, the updater and what reaches other pages. The
//! page's own behaviour runs over a scripted core in its crate
//! (`crates/kchess-page-settings/src/tests.rs`).

use super::Harness;
use crate::prefs::ViewPreference;
use serde_json::json;

#[gpui_kit::test]
fn settings_are_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open_settings("Sound");
    app.click("sound");
    assert_eq!(app.find("sound").checked(), Some(false));
    // Quit before the 400 ms save: quitting flushes it.
    let mut app = app.restart();
    app.open_settings("Sound");
    assert_eq!(app.find("sound").checked(), Some(false));
}

/// The window's place and the interface size were files each app wrote itself under one
/// temporary name: two apps on a profile saving at once lost a save ("No such file or
/// directory"). The core keeps both now, and takes an earlier release's files once.
#[gpui_kit::test]
fn an_earlier_releases_window_and_interface_size_move_into_the_core(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::interface_zoom::{Setting, setting};
    let mut app = Harness::start_with(cx, |profile| {
        let state = json!({ "x": 0, "y": 0, "width": 1100, "height": 800 });
        std::fs::write(profile.join("window-state.json"), state.to_string())
            .expect("the window state");
        std::fs::write(profile.join("interface-zoom.json"), r#"{"zoom":125}"#)
            .expect("the interface size");
    });
    assert_eq!(app.cx.update(|cx| setting(cx)), Setting::Percent(125));
    let size = app.with_window(|window, _| window.bounds().size);
    assert_eq!((size.width.as_f32(), size.height.as_f32()), (1100., 800.));
    app.wait_for_view_preference(ViewPreference::InterfaceZoom(Some(125)));
    app.wait_for_view_preference(ViewPreference::WindowState(Some(
        crate::window_state::WindowState {
            x: 0.,
            y: 0.,
            width: 1100.,
            height: 800.,
            maximized: false,
            full_screen: false,
        },
    )));
    let profile = app
        .profile
        .as_ref()
        .expect("the profile")
        .path()
        .to_path_buf();
    // Each file is removed once the core has saved its value, off the main thread: after the
    // value reads back, not with it. Looked at straight away, a busy macOS runner still had
    // `window-state.json` (2026-11-27).
    app.wait_for_app("the earlier release's files to be removed", |_| {
        !profile.join("window-state.json").exists() && !profile.join("interface-zoom.json").exists()
    });
}

/// What the Electron app left in the profile is listed with its size, and Clean up, once
/// confirmed, removes it and nothing of KChess's own.
#[gpui_kit::test]
fn storage_cleans_up_what_earlier_versions_left(cx: &mut gpui_kit::TestAppContext) {
    let mut profile = std::path::PathBuf::new();
    let mut app = Harness::start_with(cx, |dir| {
        profile = dir.to_path_buf();
        std::fs::create_dir_all(dir.join("IndexedDB/app.leveldb")).expect("IndexedDB");
        std::fs::write(
            dir.join("IndexedDB/app.leveldb/000003.log"),
            vec![0; 3 << 20],
        )
        .expect("a leftover");
        std::fs::write(dir.join("Cookies"), [0; 64]).expect("cookies");
        std::fs::create_dir_all(dir.join("databases")).expect("databases");
        std::fs::write(dir.join("databases/kept.txt"), "KChess's own").expect("an own file");
    });
    app.open_settings("Storage");
    let row = app
        .find("storage-leftovers")
        .label()
        .unwrap_or_default()
        .to_string();
    assert_eq!(row, "Files from earlier versions, 3.0 MB");
    // The bar draws the rows in the list's order, the largest first: the list is its legend.
    let mut rows: Vec<(gpui_kit::Pixels, String)> =
        ["storage-leftovers", "storage-own", "storage-other"]
            .into_iter()
            .map(|id| {
                let row = app.find(id);
                let label = row.label().unwrap_or_default();
                let title = label.split(", ").next().unwrap_or_default().to_string();
                (row.bounds().top(), title)
            })
            .collect();
    rows.sort_by(|a, b| f32::from(a.0).total_cmp(&f32::from(b.0)));
    let mut segments: Vec<(String, gpui_kit::Pixels)> = Vec::new();
    for index in 0..9usize {
        if app.shows(("storage-segment", index)) {
            let segment = app.find(("storage-segment", index));
            let label = segment.label().unwrap_or_default().to_string();
            segments.push((label, segment.bounds().size.width));
        }
    }
    let titles: Vec<&str> = rows.iter().map(|(_, title)| title.as_str()).collect();
    let drawn: Vec<&str> = segments.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(drawn, titles);
    assert!(
        segments.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "{segments:?}"
    );
    app.click("storage-leftovers-remove");
    app.click_label("Clean up");
    app.wait_gone("storage-leftovers");
    assert!(!profile.join("IndexedDB").exists() && !profile.join("Cookies").exists());
    assert!(profile.join("databases/kept.txt").exists());
}

#[gpui_kit::test]
fn a_compact_settings_dialog_shows_its_categories_or_one_with_a_way_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{px, size};
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(640.), px(620.)));
    app.click("settings");
    assert!(app.shows("settings-sections"));
    assert!(!app.shows("settings-page"));
    assert!(!app.shows("settings-categories"));
    app.click("s1-2");
    assert!(app.shows("settings-page"));
    assert!(!app.shows("settings-sections"));
    assert_eq!(
        app.find("settings-categories").label(),
        Some("All settings")
    );
    app.click("settings-categories");
    assert!(app.shows("settings-sections"));
    assert!(!app.shows("settings-page"));
    app.cx
        .simulate_window_resize(app.window, size(px(1320.), px(880.)));
    app.settle();
    assert!(app.shows("settings-sections"));
    assert!(app.shows("settings-page"));
    assert!(!app.shows("settings-categories"));
}

#[gpui_kit::test]
fn settings_opened_at_a_category_in_a_compact_window_shows_that_category(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{px, size};
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(640.), px(620.)));
    app.with_window(|window, cx| {
        crate::shell::open_settings(crate::pages::settings::Section::Sound, window, cx)
    });
    app.settle();
    assert!(app.shows("settings-page"));
    assert!(app.shows("settings-categories"));
    assert!(!app.shows("settings-sections"));
}
