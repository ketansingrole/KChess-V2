//! The keys bound to an action, as the app shows them: "⇧⌘P" on macOS, "Ctrl+Shift+P" elsewhere.

use gpui_kit::{Action, App, FocusHandle, KeyBinding, Modifiers, Window};

/// The key context a board's element (`kchess_ui_board::board`) carries while it has the keys.
pub const BOARD_CONTEXT: &str = "ChessBoard";

/// Whether a page's keys reach it: the page itself has them, or the board on it does (a board
/// takes the arrows, Enter, Space and Escape and passes every other key on to its page). Here
/// rather than with the board, so the shell (`kchess_ui_nav::page`) asks it without the board.
pub fn page_has_keys(page: &FocusHandle, window: &Window, cx: &App) -> bool {
    page.is_focused(window)
        || (page.contains_focused(window, cx)
            && window
                .context_stack()
                .last()
                .is_some_and(|context| context.contains(BOARD_CONTEXT)))
}

/// The keys bound to `action`, as the shortcuts list, Quick Pick and tooltips show them; a space
/// parts a sequence. The first binding made for it outside any context wins (`init`
/// makes the one to show first), else its first.
pub fn keys(action: &dyn Action, cx: &App) -> Option<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let first = keymap.bindings_for_action(action).next().map(binding_label);
    keymap
        .bindings_for_action(action)
        .find(|binding| binding.predicate().is_none())
        .map(binding_label)
        .or(first)
}

/// Every binding of `action`, in the order `init` makes them.
pub fn all_keys(action: &dyn Action, cx: &App) -> Vec<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap
        .bindings_for_action(action)
        .map(binding_label)
        .collect()
}

pub fn keystroke(text: &'static str) -> String {
    gpui_kit::Keystroke::parse(text).map_or_else(
        |_| text.to_string(),
        |keystroke| keystroke_label(&keystroke.modifiers, &keystroke.key, Platform::running()),
    )
}

fn binding_label(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|keystroke| {
            keystroke_label(keystroke.modifiers(), keystroke.key(), Platform::running())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    fn running() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

fn keystroke_label(modifiers: &Modifiers, key: &str, platform: Platform) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mac = platform == Platform::Mac;
    if modifiers.control {
        parts.push(if mac {
            "⌃"
        } else {
            crate::text::ui::CTRL.as_str()
        });
    }
    if modifiers.alt {
        parts.push(if mac {
            "⌥"
        } else {
            crate::text::ui::ALT.as_str()
        });
    }
    if modifiers.shift {
        parts.push(if mac {
            "⇧"
        } else {
            crate::text::ui::SHIFT.as_str()
        });
    }
    if modifiers.platform {
        parts.push(match platform {
            Platform::Mac => "⌘",
            Platform::Windows => crate::text::ui::WIN.as_str(),
            Platform::Linux => crate::text::ui::SUPER.as_str(),
        });
    }
    let key = key_label(key, platform);
    if mac {
        let mut label = parts.concat();
        label.push_str(&key);
        label
    } else {
        parts.push(&key);
        parts.join("+")
    }
}

fn key_label(key: &str, platform: Platform) -> String {
    let mac = platform == Platform::Mac;
    match key {
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "-" if mac => "−".into(),
        "-" => crate::text::ui::MINUS.into(),
        "+" if !mac => crate::text::ui::PLUS.into(),
        "escape" => crate::text::ui::ESC.into(),
        "enter" if mac => "↩".into(),
        "enter" => crate::text::ui::ENTER.into(),
        "space" => crate::text::ui::SPACE.into(),
        "delete" => crate::text::ui::DELETE.into(),
        "home" => crate::text::ui::HOME.into(),
        "end" => crate::text::ui::END.into(),
        "pageup" => crate::text::ui::PAGE_UP.into(),
        "pagedown" => crate::text::ui::PAGE_DOWN.into(),
        "tab" => crate::text::ui::TAB.into(),
        key => key.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Platform, keystroke_label};

    fn label(text: &'static str, platform: Platform) -> String {
        let keystroke = gpui_kit::Keystroke::parse(text).unwrap();
        keystroke_label(&keystroke.modifiers, &keystroke.key, platform)
    }

    #[test]
    fn a_shortcut_reads_as_its_platform_writes_it() {
        assert_eq!(label("shift-cmd-p", Platform::Mac), "⇧⌘P");
        assert_eq!(label("ctrl-cmd-s", Platform::Mac), "⌃⌘S");
        assert_eq!(label("shift-ctrl-p", Platform::Windows), "Ctrl+Shift+P");
        assert_eq!(label("ctrl-+", Platform::Linux), "Ctrl+Plus");
        assert_eq!(label("ctrl--", Platform::Windows), "Ctrl+Minus");
        assert_eq!(label("cmd--", Platform::Mac), "⌘−");
        assert_eq!(label("alt-left", Platform::Windows), "Alt+←");
        assert_eq!(label("cmd-k", Platform::Linux), "Super+K");
        assert_eq!(label("f11", Platform::Windows), "F11");
        assert_eq!(label("enter", Platform::Mac), "↩");
        assert_eq!(label("enter", Platform::Linux), "Enter");
    }
}
