//! The app's look: rules that hold across every page, which no test of one page can see.

use super::*;

/// The app's shipped sources, as (path from the repository root, text before its test module).
fn app_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    for dir in APP_SOURCES {
        sources_under(&root(), dir, &mut files).expect("the app's sources");
    }
    files
        .into_iter()
        .filter(|(path, _)| !is_test_file(path))
        .map(|(path, text)| {
            let text = shipped(&text).replace("\r\n", "\n");
            (path, text)
        })
        .collect()
}

/// Each file with a still loader: the loader icon outside `spinner`, or a "Loading…" written as
/// a plain hint, which has no spinner (`loading` has one).
fn still_loaders(files: &[(String, String)]) -> Vec<String> {
    files
        .iter()
        .filter(|(path, text)| {
            let allowed = usize::from(path == "crates/kchess-ui/src/widgets/status.rs");
            text.matches("icon(\"loader-circle\")").count() > allowed
                || text.contains("hint(\"Loading")
        })
        .map(|(path, _)| path.clone())
        .collect()
}

/// Each `Select` built without an accessible name in the builder chain that follows it, as
/// `path:line`.
fn unnamed_selects(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if !line.contains("Select::new(") || line.trim_start().starts_with("//") {
                continue;
            }
            let chain = lines[index..lines.len().min(index + 8)].join("\n");
            if !chain.contains("accessibility_label") {
                found.push(format!("{path}:{}", index + 1));
            }
        }
    }
    found
}

/// Each corner rounded by a literal size rather than the `radii` scale, as `path:line`; only
/// Settings' theme preview, a scale model of a page, rounds its own.
fn stray_corners(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let preview = text
            .find("fn theme_preview(")
            .map(|start| (start, start + text[start..].find("\n}").unwrap_or(0)));
        for (at, _) in text.match_indices(".rounded") {
            let call = &text[at..];
            let literal = call.find('(').is_some_and(|open| {
                call[open + 1..].starts_with("px(") && !call[..open].contains('\n')
            });
            let in_preview = preview.is_some_and(|(start, end)| (start..end).contains(&at));
            if literal && !in_preview {
                found.push(format!("{path}:{}", text[..at].lines().count()));
            }
        }
    }
    found
}

/// Each file drawing a large ticking time without tabular figures, whose digits then shift
/// sideways on every tick. The clocks of Puzzle Rush, timed practice runs and Over the board's
/// chess clock draw through `widgets::timer`; the title bar's "Updating N%" is anchored on the
/// right, so a proportional figure moved the button's left edge with every percent.
fn proportional_timers(files: &[(String, String)]) -> Vec<String> {
    let text_of = |wanted: &str| {
        files
            .iter()
            .find(|(path, _)| path == wanted)
            .map_or("", |(_, text)| text.as_str())
    };
    let mut found: Vec<String> = [
        "crates/kchess-page-puzzles/src/rush.rs",
        "crates/kchess-page-practice/src/run.rs",
        "crates/kchess-page-local/src/clock.rs",
    ]
    .iter()
    .filter(|path| !text_of(path).contains("widgets::timer("))
    .map(|path| path.to_string())
    .collect();
    let updates = "apps/gpui/src/updates/view.rs";
    let text = text_of(updates);
    let button = text
        .find("fn title_bar_button")
        .map(|at| &text[at..])
        .map(|rest| &rest[..rest.find("\n}\n").unwrap_or(rest.len())]);
    if !button.is_some_and(|button| button.contains(".font_features(crate::widgets::tabular())")) {
        found.push(updates.to_string());
    }
    found
}

/// Every wait turns: the Lichess seek card once showed a loader that never moved.
#[test]
fn every_loader_in_the_app_is_the_turning_spinner() {
    let found = still_loaders(&app_sources());
    assert!(found.is_empty(), "a still loader in {found:?}");
}

#[test]
fn a_still_loader_is_found() {
    let files = [
        file(
            "crates/kchess-ui/src/widgets/status.rs",
            "icon(\"loader-circle\")",
        ),
        file("apps/gpui/src/a.rs", "hint(\"Loading games…\")"),
        file("apps/gpui/src/b.rs", "icon(\"loader-circle\")"),
        file("apps/gpui/src/c.rs", "widgets::loading(\"Loading games…\")"),
    ];
    assert_eq!(
        still_loaders(&files),
        ["apps/gpui/src/a.rs", "apps/gpui/src/b.rs"]
    );
}

/// A select's placeholder and value are never its accessible name (GPUI Kit 0.9), so each one
/// is named where it is built. Most of the unnamed ones sat behind a connected account, where
/// the end-to-end audit cannot reach.
#[test]
fn every_select_in_the_app_is_named() {
    let found = unnamed_selects(&app_sources());
    assert!(found.is_empty(), "an unnamed select at {found:?}");
}

#[test]
fn an_unnamed_select_is_found_with_its_line() {
    let files = [file(
        "apps/gpui/src/a.rs",
        "Select::new(&a)\n    .accessibility_label(\"Speed\");\n// Select::new(&b)\n\
         Select::new(&c)\n    .w_full();\n",
    )];
    assert_eq!(unnamed_selects(&files), ["apps/gpui/src/a.rs:4"]);
}

#[test]
fn every_corner_in_the_app_comes_from_the_radius_scale() {
    let found = stray_corners(&app_sources());
    assert!(found.is_empty(), "corners outside `radii`: {found:?}");
}

#[test]
fn a_literal_corner_is_found_outside_the_theme_preview() {
    let files = [file(
        "apps/gpui/src/a.rs",
        "div().rounded(radii::BOX)\ndiv().rounded(px(3.))\nfn theme_preview() {\n    \
         div().rounded(px(2.))\n}\n",
    )];
    assert_eq!(stray_corners(&files), ["apps/gpui/src/a.rs:2"]);
}

#[test]
fn ticking_times_in_the_app_hold_still() {
    let found = proportional_timers(&app_sources());
    assert!(found.is_empty(), "proportional figures in {found:?}");
}

#[test]
fn a_clock_without_tabular_figures_is_found() {
    let files = [
        file(
            "crates/kchess-page-puzzles/src/rush.rs",
            "widgets::timer(text)",
        ),
        file(
            "crates/kchess-page-practice/src/run.rs",
            "div().child(text)",
        ),
        file(
            "crates/kchess-page-local/src/clock.rs",
            "widgets::timer(text)",
        ),
        file(
            "apps/gpui/src/updates/view.rs",
            "fn title_bar_button() {\n    label(percent)\n}\n",
        ),
    ];
    assert_eq!(
        proportional_timers(&files),
        [
            "crates/kchess-page-practice/src/run.rs",
            "apps/gpui/src/updates/view.rs"
        ]
    );
}

/// Each place reading the player's look and feel through the Settings model by hand, as
/// `path:line`: `settings::frontend(cx)` reads it in one call, and 37 hand-written five-line
/// chains of `global::<SettingsHandle>().0.read(cx).settings.frontend` had grown beside it.
fn frontend_read_by_hand(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if path == "crates/kchess-ui-app/src/settings.rs" {
            continue;
        }
        for (at, _) in text.match_indices("global::<SettingsHandle>()") {
            let chain: String = text[at..]
                .chars()
                .take(160)
                .filter(|c| !c.is_whitespace())
                .collect();
            let Some(rest) = chain.strip_prefix("global::<SettingsHandle>().0.read(") else {
                continue;
            };
            if rest
                .split_once(')')
                .is_some_and(|(_, after)| after.starts_with(".settings.frontend"))
            {
                found.push(format!("{path}:{}", text[..at].matches('\n').count() + 1));
            }
        }
    }
    found
}

#[test]
fn the_app_reads_its_look_and_feel_in_one_call() {
    let found = frontend_read_by_hand(&app_sources());
    assert!(
        found.is_empty(),
        "read with `crate::settings::frontend(cx)` at {found:?}"
    );
}

#[test]
fn a_look_and_feel_read_by_hand_is_found_with_its_line() {
    let files = [
        file(
            "apps/gpui/src/a.rs",
            "let sound = cx.global::<SettingsHandle>().0.read(cx).settings.sound;\nlet blindfold = cx\n    \
             .global::<SettingsHandle>()\n    .0\n    .read(cx)\n    .settings\n    .frontend\n    .blindfold;\n",
        ),
        file(
            "crates/kchess-ui-app/src/settings.rs",
            "&cx.global::<SettingsHandle>().0.read(cx).settings.frontend",
        ),
    ];
    assert_eq!(frontend_read_by_hand(&files), ["apps/gpui/src/a.rs:3"]);
}
