//! Every page's controls at the minimum, a mid and the default window size: each has an accessible
//! name, lies inside the window across (a page scrolls only down), and overlaps no other control.
//! No control is under 24 px (WCAG 2.5.8). A button or select in a row with a bar of pills is the
//! bar's height: History's Export was 24 px beside a 30 px bar.
use gpui_kit::{px, size};

use super::{Harness, SIZES};
use crate::pages::Page;

fn spoken_tree(app: &mut Harness) -> Vec<(String, String, String, Option<u64>)> {
    app.with_window(super::draw);
    let tree = app
        .with_window(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is connected");
    let tree: serde_json::Value = serde_json::from_str(&tree).expect("the tree is JSON");
    let text = |aria: &serde_json::Value, key: &str| {
        aria.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    tree["nodes"]
        .as_object()
        .expect("the tree's nodes")
        .values()
        .map(|node| {
            let aria = &node["aria"];
            (
                text(aria, "role"),
                text(aria, "label"),
                text(aria, "value"),
                aria.get("level").and_then(serde_json::Value::as_u64),
            )
        })
        .collect()
}

#[gpui_kit::test]
fn every_page_reads_its_headings_and_text_to_a_screen_reader(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx)
        .simulate_accessibility_activation();
    let (width, height) = SIZES[2];
    app.cx
        .simulate_window_resize(app.window, size(px(width), px(height)));
    let mut missing = Vec::new();
    let mut sections = 0;
    for page in Page::all().filter(|page| *page != Page::Settings) {
        let label = page.info().label;
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        app.settle();
        let nodes = spoken_tree(&mut app);
        let headings = |level: u64| {
            nodes
                .iter()
                .filter(move |(role, _, _, at)| role == "Heading" && *at == Some(level))
        };
        let names_page = |name: &String| {
            name == label
                || name
                    .strip_prefix(label)
                    .is_some_and(|tab| tab.starts_with(" › "))
        };
        if !headings(1).any(|(_, name, _, _)| names_page(name)) {
            missing.push(format!("{label}: no level-1 heading naming it"));
        }
        if headings(2).any(|(_, name, _, _)| name.is_empty()) {
            missing.push(format!("{label}: a heading with no name"));
        }
        sections += headings(2).count();
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert!(
        sections > 10,
        "only {sections} section headings on every page"
    );
}

#[gpui_kit::test]
fn the_analysis_board_reads_its_evaluation_to_a_screen_reader(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx)
        .simulate_accessibility_activation();
    app.with_window(|window, cx| crate::shell::open(Page::Analysis, window, cx));
    app.settle();
    let nodes = spoken_tree(&mut app);
    let meters: Vec<_> = nodes
        .iter()
        .filter(|(role, name, _, _)| role == "Meter" && name == "Evaluation")
        .collect();
    assert!(
        !meters.is_empty() && meters.iter().all(|(_, _, value, _)| !value.is_empty()),
        "{meters:?}"
    );
}
