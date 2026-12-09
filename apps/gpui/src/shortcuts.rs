//! The keyboard shortcuts, listed in a dialog (View → Keyboard Shortcuts, ⌘/ or Quick Pick): the
//! app's, and the keys the boards take while no text field has them.

use crate::theme::font;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use kchess_ui::space;

use crate::theme::Palette;
use kchess_ui::keys::keystroke;

pub(crate) use kchess_ui_nav::page::PageKey;

/// A page's keys as the list's rows.
fn rows<A>(keys: &[PageKey<A>]) -> impl Iterator<Item = (&'static str, String)> + '_ {
    keys.iter()
        .map(|entry| (entry.does, entry.shown.to_string()))
}

/// Each group's heading and its rows: what a key does, and the keys (space-separated chips). The
/// app's keys read from their bindings; the boards' own keys are their pages'.
pub(crate) fn groups(cx: &App) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    use crate::menu::{self, *};
    use gpui_kit::component::input::{Copy, Paste, Redo, Undo};

    let keys = |action: &dyn Action| menu::keys(action, cx).unwrap_or_default();
    vec![
        (
            "App",
            vec![
                ("Search", keys(&Search)),
                ("Search this page", keys(&Find)),
                ("New game, study or analysis", keys(&New)),
                ("Run a command", keys(&Commands)),
                ("Open a copied game, FEN or link", keys(&Paste)),
                ("Copy the board's game or position", keys(&Copy)),
                ("Settings", keys(&OpenSettings)),
                ("Back", keys(&GoBack)),
                ("Forward", keys(&GoForward)),
                (
                    "The sidebar's first nine pages",
                    format!("{} … {}", keys(&GoToPage1), keys(&GoToPage9)),
                ),
                ("Show / hide the sidebar", keys(&ToggleSidebar)),
                ("Notifications", keys(&ShowNotifications)),
                ("Back to the list", keystroke("escape")),
                (
                    "Zoom in / out",
                    format!("{} {}", keys(&ZoomIn), keys(&ZoomOut)),
                ),
                ("Actual size", keys(&ActualSize)),
                (
                    "Keyboard shortcuts",
                    menu::all_keys(&ShowShortcuts, cx).join(" "),
                ),
            ],
        ),
        (
            "Boards",
            vec![
                ("Previous / next move", "← →".to_string()),
                ("First / last move", "Home End".to_string()),
                ("Flip board", keys(&FlipBoard)),
                (
                    "After Tab to the board: move, pick up or put down, let go",
                    format!("← ↑ → ↓ {} {}", keystroke("enter"), keystroke("escape")),
                ),
                (
                    "Take back, against the computer or over the board",
                    keys(&Undo),
                ),
                ("Switch sides against the computer", "S".to_string()),
                ("Zen mode", keys(&ToggleZen)),
                ("Game sounds off / on", keys(&ToggleSound)),
                (
                    "Undo an edit, on the analysis board or in the editor",
                    keys(&Undo),
                ),
                ("Redo, or play moves taken back again", keys(&Redo)),
            ],
        ),
        (
            "Analysis board",
            std::iter::once((
                "Into / out of a variation",
                format!("{} {}", keystroke("shift-right"), keystroke("shift-left")),
            ))
            .chain(rows(crate::pages::analysis::KEYS))
            .collect(),
        ),
        (
            "Lichess games",
            vec![(
                "Confirm / cancel a correspondence move",
                format!("{} {}", keystroke("enter"), keystroke("escape")),
            )],
        ),
        (
            "Puzzles",
            rows(crate::pages::puzzles::KEYS)
                .chain([
                    ("Next puzzle, once one is over", keystroke("enter")),
                    (
                        "Storm, Streak or Rush again, once a run is over",
                        keystroke("enter"),
                    ),
                    ("Next due mistake, once one is solved", keystroke("enter")),
                    ("Next lesson step, once one is done", keystroke("enter")),
                ])
                .collect(),
        ),
        (
            "Chess clock",
            rows(crate::pages::local::CLOCK_KEYS).collect(),
        ),
        editor_keys(),
    ]
}

fn editor_keys() -> (&'static str, Vec<(&'static str, String)>) {
    (
        "Board editor",
        vec![
            (
                "White's king, queen, rook, bishop, knight or pawn",
                "K Q R B N P".to_string(),
            ),
            (
                "Black's",
                format!("{} … {}", keystroke("shift-k"), keystroke("shift-p")),
            ),
            ("Eraser", "X".to_string()),
            ("Pointer", keystroke("escape")),
        ],
    )
}

/// Open the list over the window.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        // A short window scrolls the list rather than cut it off.
        let room = (window.viewport_size().height - px(180.)).max(px(160.));
        dialog
            .title("Keyboard shortcuts")
            .w(px(420.))
            .child(list(&palette, room, cx))
    });
}

fn list(palette: &Palette, height: Pixels, cx: &App) -> impl IntoElement {
    v_flex()
        .id("shortcuts")
        .test_support()
        .max_h(height)
        .overflow_y_scroll()
        .gap(space::M)
        .children(groups(cx).into_iter().map(|(heading, rows)| {
            v_flex()
                .gap(space::XS)
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(heading),
                )
                .children(rows.into_iter().map(|(action, keys)| {
                    h_flex()
                        .justify_between()
                        .gap(space::M)
                        .text_size(font::BODY)
                        .child(action)
                        .child(crate::palette::kbd(&keys, palette))
                }))
        }))
}

#[cfg(test)]
mod tests {
    use super::groups;

    /// Every shortcut names what it does and its keys, once, and the app's keys read as their
    /// bindings do.
    #[gpui_kit::test]
    fn every_shortcut_has_its_keys(cx: &mut gpui_kit::TestAppContext) {
        let groups = cx.update(|cx| {
            crate::menu::init(cx);
            groups(cx)
        });
        let app = &groups[0].1;
        let row = |name: &str| {
            app.iter()
                .find(|(action, _)| *action == name)
                .map(|(_, keys)| keys.as_str())
        };
        if cfg!(target_os = "macos") {
            assert_eq!(row("Run a command"), Some("⇧⌘P"));
            assert_eq!(row("Zoom in / out"), Some("⌘+ ⌘−"));
            assert_eq!(row("Keyboard shortcuts"), Some("⌘/ ⌘? ?"));
            assert_eq!(row("Show / hide the sidebar"), Some("⌃⌘S"));
            assert_eq!(row("Back"), Some("⌘["));
        } else {
            assert_eq!(row("Run a command"), Some("Ctrl+Shift+P"));
            assert_eq!(row("Zoom in / out"), Some("Ctrl+Plus Ctrl+Minus"));
            assert_eq!(row("Keyboard shortcuts"), Some("Ctrl+/ Ctrl+? F1 ?"));
            assert_eq!(row("Back"), Some("Alt+←"));
        }
        let mut seen = std::collections::HashSet::new();
        for (heading, rows) in groups {
            assert!(!rows.is_empty(), "{heading}");
            for (action, keys) in rows {
                assert!(!keys.trim().is_empty(), "{action}");
                assert!(seen.insert((heading, action)), "{heading}: {action} twice");
            }
        }
    }
}
