//! The board surface every game page shares (Play with computer, Over the board, the Lichess
//! game, Watch, Broadcasts and a game gone through in Game history; the analysis board steps its
//! tree with the same wheel): the keys and the mouse wheel that step through the moves, a click
//! giving the keys back to the page (every board page's), the move box,
//! the running clock that redraws only when a face changes, the low-time warning, and the
//! board's blindfold and premove. F turns the board through the app's keymap
//! (`menu::FlipBoard`), so every page that turns its board answers it.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kchess_ui::space;
use kchess_ui::theme::font;
use shakmaty::Color;
use shakmaty::variant::VariantPosition;

use crate::board::BoardState;
use crate::game::view::{Way, Wheel};
use crate::theme::Palette;
use crate::widgets;
use gpui_kit::component::v_flex;

/// A page whose board steps through the moves of a game.
pub trait Steps: Sized + 'static {
    /// The move shown and how many there are; `None` while the page shows no moves to step
    /// through (the chess clock), or when its moves are a tree it steps through by `turn`.
    fn steps(&self, cx: &App) -> Option<(usize, usize)>;

    /// Show the position after `ply` moves.
    fn step_to(&mut self, ply: usize, window: &mut Window, cx: &mut Context<Self>);

    /// The mouse wheel's turn so far.
    fn wheel(&mut self) -> &mut Wheel;

    /// One move back or on, as the mouse wheel steps.
    fn step_by(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ply, count)) = self.steps(cx) {
            self.step_to(way.from(ply, count), window, cx);
        }
    }
}

/// A click anywhere in the element gives the keys back to the page (`focus`), before a text
/// field such as the move box takes them for itself, as a click outside a text field does in the
/// browser.
pub trait TakesKeys: InteractiveElement + Sized {
    fn takes_keys(self, focus: &FocusHandle) -> Self {
        let page = focus.clone();
        self.capture_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left {
                window.focus(&page, cx);
            }
        })
    }
}

impl<E: InteractiveElement> TakesKeys for E {}

/// The page's root as a board surface: it keeps the keys (`takes_keys`), and the arrows, Home
/// and End step through the moves when no text field has them.
pub fn keys<V: Steps, E: InteractiveElement>(
    element: E,
    focus: &FocusHandle,
    cx: &mut Context<V>,
) -> E {
    element.track_focus(focus).takes_keys(focus).on_key_down({
        let page = focus.clone();
        cx.listener(move |this: &mut V, event: &KeyDownEvent, window, cx| {
            if !crate::board::page_has_keys(&page, window, cx)
                || event.keystroke.modifiers.modified()
            {
                return;
            }
            let Some((ply, count)) = this.steps(cx) else {
                return;
            };
            if let Some(next) =
                crate::game::view::navigate(event.keystroke.key.as_str(), ply, count)
            {
                this.step_to(next, window, cx);
                cx.stop_propagation();
            }
        })
    })
}

/// The board's column, where the mouse wheel steps through the moves, as on Lichess.
pub fn wheel<V: Steps, E: InteractiveElement>(column: E, cx: &mut Context<V>) -> E {
    column.on_scroll(
        cx.listener(|this: &mut V, event: &ScrollEvent, window, cx| {
            if let Some(way) = this
                .wheel()
                .turn(event.delta.pixel_delta(window.line_height()))
            {
                this.step_by(way, window, cx);
            }
            cx.stop_propagation();
        }),
    )
}

/// What the clock faces showed at the last tick: a tick redraws only when one changes.
pub struct Faces<T>(Option<T>);

impl<T> Default for Faces<T> {
    fn default() -> Self {
        Faces(None)
    }
}

impl<T: PartialEq> Faces<T> {
    /// The faces show `shown` now: whether that differs from the last tick's.
    pub fn changed(&mut self, shown: T) -> bool {
        let changed = self.0.as_ref() != Some(&shown);
        self.0 = Some(shown);
        changed
    }
}

impl<T: PartialEq + Clone, const N: usize> Faces<[T; N]> {
    /// Which of the faces show something else than at the last tick.
    pub fn each_changed(&mut self, shown: [T; N]) -> [bool; N] {
        let before = self.0.replace(shown.clone());
        std::array::from_fn(|ix| before.as_ref().map(|before| &before[ix]) != Some(&shown[ix]))
    }
}

/// The blindfold and premove settings on a board: blindfold hides the pieces while the game is
/// `live`, and `premove`, the side waiting for its turn, may queue a move when premoves are on.
pub fn board_options(state: &mut BoardState, live: bool, premove: Option<Color>, cx: &App) {
    let frontend = crate::settings::frontend(cx);
    state.blindfold = frontend.blindfold && live;
    state.premove = premove.filter(|_| frontend.premove);
}

/// The box a move is typed into, SAN or UCI, and what it says of a move it cannot play, under
/// the board (`lone`, or `message` on a page that lays the box out itself).
pub struct MoveBox {
    pub input: Entity<InputState>,
    message: Option<SharedString>,
    refusals: u64,
    /// The page showing the box, redrawn when what the box says changes.
    page: EntityId,
}

impl MoveBox {
    /// A move box whose Enter calls `typed` on the page.
    pub fn new<V: 'static>(
        typed: fn(&mut V, &mut Window, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (MoveBox, Subscription) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a move"));
        let subscription = cx.subscribe_in(&input, window, move |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                typed(this, window, cx);
            }
        });
        (
            MoveBox {
                input,
                message: None,
                refusals: 0,
                page: cx.entity_id(),
            },
            subscription,
        )
    }

    /// The text typed, trimmed.
    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    /// The move typed, as UCI, when it is legal in `position`: the box is emptied. Otherwise it
    /// says what it takes, and its page is redrawn to show it. `None` too when nothing is typed.
    pub fn take(
        &mut self,
        position: Option<&VariantPosition>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        let text = self.text(cx);
        if text.is_empty() {
            return None;
        }
        let uci = position.and_then(|position| kchess_domain::position::typed_uci(position, &text));
        match &uci {
            Some(_) => {
                self.message = None;
                self.input
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            None => {
                self.message = Some(SharedString::new_static(REFUSED));
                self.refusals += 1;
            }
        }
        cx.notify(self.page);
        uci
    }

    /// The move typed, as `take` takes it, at `setup`.
    pub fn take_at(
        &mut self,
        setup: &kchess_domain::variant::Setup,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.take(setup.position().as_ref(), window, cx)
    }

    /// The box says nothing of the last move typed.
    pub(crate) fn clear_message(&mut self) {
        self.message = None;
    }

    pub fn message(&self, palette: &Palette) -> Vec<AnyElement> {
        let live = widgets::live_region("move-box-live", self.spoken()).into_any_element();
        let shown = self.message.clone().map(|message| {
            div()
                .id("move-box-message")
                .test_support()
                .role(Role::Status)
                .aria_label(message.clone())
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(message)
                .into_any_element()
        });
        std::iter::once(live).chain(shown).collect()
    }

    fn spoken(&self) -> SharedString {
        spoken_message(self.message.as_ref(), self.refusals)
    }

    /// The box on a line of its own under the board, `enabled` when a move may be typed, with
    /// what it says below.
    pub fn lone(&self, enabled: bool, palette: &Palette) -> Div {
        v_flex()
            .w_full()
            .items_end()
            .gap(space::XS)
            .child(widgets::lone_entry(widgets::move_entry(
                &self.input,
                enabled,
                palette,
            )))
            .children(self.message(palette))
    }
}

/// What the move box says of a move it cannot play.
const REFUSED: &str = "Enter a legal move, such as Nf3 or g1f3";

fn spoken_message(message: Option<&SharedString>, refusals: u64) -> SharedString {
    match message {
        Some(message) if refusals % 2 == 1 => format!("{message}\u{200b}").into(),
        Some(message) => message.clone(),
        None => SharedString::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::Faces;

    #[test]
    fn each_refusal_is_new_text_to_speak() {
        use super::{REFUSED, spoken_message};
        let refused = gpui_kit::SharedString::new_static(REFUSED);
        let first = spoken_message(Some(&refused), 1);
        let second = spoken_message(Some(&refused), 2);
        assert_ne!(first, second);
        assert_eq!(first.trim_end_matches('\u{200b}'), REFUSED);
        assert_eq!(second, REFUSED);
        assert_eq!(spoken_message(None, 2), "");
    }

    /// A tick redraws only the faces that show something new.
    #[test]
    fn a_tick_redraws_only_a_changed_face() {
        let mut faces = Faces::default();
        assert_eq!(faces.each_changed(["5:00", "5:00"]), [true, true]);
        assert_eq!(faces.each_changed(["4:59", "5:00"]), [true, false]);
        assert_eq!(faces.each_changed(["4:59", "5:00"]), [false, false]);
        let mut both = Faces::default();
        assert!(both.changed(("1:00", "1:00")));
        assert!(!both.changed(("1:00", "1:00")));
        assert!(both.changed(("0:59", "1:00")));
    }
}
