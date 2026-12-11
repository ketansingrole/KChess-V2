use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use shakmaty::Color;
use shakmaty::variant::VariantPosition;

use crate::board::BoardState;
use crate::game::view::{Way, Wheel};
use crate::theme::Palette;
use crate::widgets;
use gpui_kit::component::v_flex;

pub trait Steps: Sized + 'static {
    fn steps(&self, cx: &App) -> Option<(usize, usize)>;

    fn step_to(&mut self, ply: usize, window: &mut Window, cx: &mut Context<Self>);

    fn wheel(&mut self) -> &mut Wheel;

    fn step_by(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ply, count)) = self.steps(cx) {
            self.step_to(way.from(ply, count), window, cx);
        }
    }
}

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

pub struct Faces<T>(Option<T>);

impl<T> Default for Faces<T> {
    fn default() -> Self {
        Faces(None)
    }
}

impl<T: PartialEq> Faces<T> {
    pub fn changed(&mut self, shown: T) -> bool {
        let changed = self.0.as_ref() != Some(&shown);
        self.0 = Some(shown);
        changed
    }
}

impl<T: PartialEq + Clone, const N: usize> Faces<[T; N]> {
    pub fn each_changed(&mut self, shown: [T; N]) -> [bool; N] {
        let before = self.0.replace(shown.clone());
        std::array::from_fn(|ix| before.as_ref().map(|before| &before[ix]) != Some(&shown[ix]))
    }
}

pub fn board_options(state: &mut BoardState, live: bool, premove: Option<Color>, cx: &App) {
    let frontend = crate::settings::frontend(cx);
    state.blindfold = frontend.blindfold && live;
    state.premove = premove.filter(|_| frontend.premove);
}

pub struct MoveBox {
    pub input: Entity<InputState>,
    message: Option<SharedString>,
    refusals: u64,
    page_to_redraw: EntityId,
}

impl MoveBox {
    pub fn new<V: 'static>(
        typed: fn(&mut V, &mut Window, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (MoveBox, Subscription) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::board::TYPE_A_MOVE,
                window,
                cx,
            )
        });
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
                page_to_redraw: cx.entity_id(),
            },
            subscription,
        )
    }

    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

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
                self.message = Some(REFUSED.text());
                self.refusals += 1;
            }
        }
        cx.notify(self.page_to_redraw);
        uci
    }

    pub fn take_at(
        &mut self,
        setup: &kchess_domain::variant::Setup,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.take(setup.position().as_ref(), window, cx)
    }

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

const REFUSED: kchess_ui::text::Message = text::board::ENTER_A_LEGAL_MOVE_SUCH_AS;

fn spoken_message(message: Option<&SharedString>, refusals: u64) -> SharedString {
    match message {
        Some(message) if refusals % 2 == 1 => format!("{message}\u{200b}").into(),
        Some(message) => message.clone(),
        None => SharedString::default(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_refusal_is_new_text_to_speak() {
        use super::{REFUSED, spoken_message};
        let refused = REFUSED.text();
        let first = spoken_message(Some(&refused), 1);
        let second = spoken_message(Some(&refused), 2);
        assert_ne!(first, second);
        assert_eq!(first.trim_end_matches('\u{200b}'), REFUSED.as_str());
        assert_eq!(second, REFUSED.as_str());
        assert_eq!(spoken_message(None, 2), "");
    }
}
