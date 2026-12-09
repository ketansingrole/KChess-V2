//! What both new-game dialogs share (Play with computer's options, Over the board's new game):
//! the variant list and its hint, the Chess960 number with a random one, the optional FEN, the
//! clock list (`CLOCKS`), and Cancel and Start.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, WindowExt as _, h_flex};
use gpui_kit::*;
use kchess_domain::variant::Variant;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::type_scale;

use super::{CLOCKS, chess960, drawn};
use crate::theme::Palette;
use crate::widgets;

/// A list of labels, as both dialogs' selects hold them.
pub type Choices = Entity<SelectState<Vec<SharedString>>>;

/// The row chosen in `select`: the first while none is.
pub fn row(select: &Choices, cx: &App) -> usize {
    select
        .read(cx)
        .selected_index(cx)
        .map_or(0, |index| index.row)
}

/// The Chess960 position number typed, from 0 to 959.
pub fn number960(text: &str) -> Option<i64> {
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|n| (0..=959).contains(n))
}

/// The number of the Chess960 start `fen`, when it is one.
pub fn chess960_number(fen: &str) -> Option<i64> {
    (0..960).find(|&n| chess960(n) == fen)
}

/// "Crazyhouse start": what an empty FEN field starts from.
pub fn start_label(variant: Variant) -> String {
    format!("{} start", variant.label())
}

/// `variants`' list, on the one at `row`.
pub fn variant_select<T: 'static>(
    variants: impl Iterator<Item = Variant>,
    row: usize,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Choices {
    cx.new(|cx| {
        SelectState::new(
            variants
                .map(|variant| SharedString::from(variant.label()))
                .collect(),
            Some(IndexPath::new(row)),
            window,
            cx,
        )
    })
}

/// The clocks' list (`CLOCKS`), on the one at `row`.
pub fn clock_select<T: 'static>(row: usize, window: &mut Window, cx: &mut Context<T>) -> Choices {
    cx.new(|cx| {
        SelectState::new(
            CLOCKS
                .iter()
                .map(|(label, _)| SharedString::from(*label))
                .collect(),
            Some(IndexPath::new(row)),
            window,
            cx,
        )
    })
}

/// The minutes and increment of the clock at `row` of `CLOCKS`; none for "∞".
pub fn clock_at(row: usize) -> Option<(f64, f64)> {
    CLOCKS.get(row).and_then(|(_, clock)| *clock)
}

/// A random Chess960 number put in `number`; false when the system had none to give.
pub fn draw_number(number: &Entity<InputState>, window: &mut Window, cx: &mut App) -> bool {
    let Some(n) = drawn(kchess_games::random_chess960()) else {
        return false;
    };
    number.update(cx, |input, cx| input.set_value(n.to_string(), window, cx));
    true
}

/// The variant's list, with what is different about the variant chosen under it.
pub fn variant_field(variant: &Choices, hint: Option<String>, palette: &Palette) -> Div {
    widgets::field(
        "Variant",
        Select::new(variant).accessibility_label("Choose a variant"),
        None,
        palette,
    )
    .children(hint.map(|hint| {
        div()
            .text_size(type_scale::BODY)
            .text_color(palette.text_muted)
            .child(hint)
    }))
}

/// Chess960's position number, and Random, which runs `on_random`.
pub fn chess960_field(
    number: &Entity<InputState>,
    problem: Option<SharedString>,
    on_random: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> Div {
    h_flex()
        .items_end()
        .gap(space::S)
        .child(
            widgets::field(
                "Position number (0–959)",
                Input::new(number).aria_label("Position number (0–959)"),
                problem,
                palette,
            )
            .flex_1(),
        )
        .child(
            Button::new("random-960")
                .outline()
                .icon(icon("shuffle"))
                .label("Random")
                .on_click(on_random),
        )
}

/// The FEN a variant game starts from, its usual start while it is empty.
pub fn start_fen_field(
    fen: &Entity<InputState>,
    problem: Option<SharedString>,
    palette: &Palette,
) -> Div {
    widgets::field(
        "Start from a FEN (optional)",
        Input::new(fen).aria_label("Start from a FEN (optional)"),
        problem,
        palette,
    )
}

/// Cancel, and the button that starts the game, `start` (its id and label), unless `blocked`.
pub fn actions(
    cancel: &'static str,
    (start, label): (&'static str, &'static str),
    blocked: bool,
    on_start: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .justify_end()
        .gap(space::S)
        .child(
            Button::new(cancel)
                .ghost()
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
        .child(
            Button::new(start)
                .primary()
                .label(label)
                .disabled(blocked)
                .on_click(on_start),
        )
}

#[cfg(test)]
mod tests {
    use super::{chess960, chess960_number, clock_at, number960};

    #[test]
    fn a_chess960_number_is_from_0_to_959() {
        assert_eq!(number960("0"), Some(0));
        assert_eq!(number960(" 959 "), Some(959));
        for refused in ["960", "-1", "", "five", "1.5"] {
            assert_eq!(number960(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_chess960_start_has_its_number() {
        assert_eq!(chess960_number(&chess960(42)), Some(42));
        assert_eq!(
            chess960_number(kchess_domain::rules::INITIAL_FEN),
            Some(518)
        );
        assert_eq!(chess960_number("8/8/8/8/8/8/8/8 w - - 0 1"), None);
    }

    #[test]
    fn the_first_clock_is_none() {
        assert_eq!(clock_at(0), None);
        assert_eq!(clock_at(1), Some((3., 2.)));
        assert_eq!(clock_at(usize::MAX), None);
    }
}
