use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::select::{SelectDelegate, SelectItem, SelectState};
use gpui_kit::{App, Context, Global, SharedString, Window};

use crate::text::Message;

#[derive(Default)]
pub struct LanguageShown(u64);

impl Global for LanguageShown {}

pub fn announce(cx: &mut App) {
    let next = cx.try_global::<LanguageShown>().map_or(0, |shown| shown.0) + 1;
    cx.set_global(LanguageShown(next));
}

pub fn on_change<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    relabel: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) {
    if !cx.has_global::<LanguageShown>() {
        cx.set_global(LanguageShown::default());
    }
    cx.observe_global_in::<LanguageShown>(window, relabel)
        .detach();
}

pub trait Wording: 'static {
    fn words(&self) -> SharedString;
}

impl Wording for Message {
    fn words(&self) -> SharedString {
        self.text()
    }
}

impl<F, S> Wording for F
where
    F: Fn() -> S + 'static,
    S: Into<SharedString>,
{
    fn words(&self) -> SharedString {
        self().into()
    }
}

pub trait Placeholder: Sized + 'static {
    fn placeholder_in_language(
        self,
        wording: impl Wording,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self;
}

macro_rules! placeholder_in_language {
    ($state:ty) => {
        impl Placeholder for $state {
            fn placeholder_in_language(
                self,
                wording: impl Wording,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) -> Self {
                let shown = wording.words();
                on_change(window, cx, move |input: &mut Self, window, cx| {
                    input.set_placeholder(wording.words(), window, cx);
                });
                self.placeholder(shown)
            }
        }
    };
}

placeholder_in_language!(InputState);
placeholder_in_language!(TextareaState);

pub fn select<D>(
    items: impl Fn(&App) -> D + 'static,
    selected: Option<IndexPath>,
    window: &mut Window,
    cx: &mut Context<SelectState<D>>,
) -> SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    let state = SelectState::new(items(cx), selected, window, cx);
    on_change(window, cx, move |state, window, cx| {
        relabel_select(state, items(cx), window, cx);
    });
    state
}

pub fn relabel_select<D>(
    state: &mut SelectState<D>,
    items: D,
    window: &mut Window,
    cx: &mut Context<SelectState<D>>,
) where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    let selected = state.selected_index(cx);
    state.set_items(items, window, cx);
    state.set_selected_index(selected, window, cx);
}
