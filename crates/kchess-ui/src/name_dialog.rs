//! A dialog that asks for a name (Rename study, Add chapter, Save as study): its field, Cancel and
//! the confirm button, which Return presses too (the dialog's OK). `done` gets the trimmed name and closes the
//! dialog itself, or keeps it open with an error.

use crate::space;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::*;

use crate::text::{self, Message};
use crate::theme::Palette;

type Done = Rc<dyn Fn(String, Entity<NameDialog>, &mut Window, &mut App)>;

pub struct NameDialog {
    input: Entity<InputState>,
    confirm: Message,
    error: Option<SharedString>,
    done: Done,
}

impl NameDialog {
    /// Open the dialog with `value` in its field.
    pub fn open(
        title: Message,
        value: &str,
        confirm: Message,
        window: &mut Window,
        cx: &mut App,
        done: impl Fn(String, Entity<NameDialog>, &mut Window, &mut App) + 'static,
    ) {
        let value = value.to_string();
        let view = cx.new(|cx| NameDialog {
            input: cx.new(|cx| InputState::new(window, cx).default_value(value)),
            confirm,
            error: None,
            done: Rc::new(done),
        });
        let input = view.read(cx).input.clone();
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            let submit = view.clone();
            dialog
                .title(title)
                .w(crate::dialog_size::DialogSize::Small)
                .child(view.clone())
                // Return is the dialog's OK; the name closes it only once it is taken.
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |dialog, cx| dialog.submit(window, cx));
                    false
                })
        });
        // The dialog takes the focus as it opens; the field gets it once it is shown.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
    }

    /// Show why the name was not taken; the dialog stays open.
    pub fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.error = None;
        (self.done)(name, cx.entity(), window, cx);
    }
}

impl Render for NameDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.input.read(cx).value().trim().is_empty();
        v_flex()
            .gap(space::M)
            .child(Input::new(&self.input).aria_label(text::NAME))
            .child(crate::widgets::dialog_footer(
                self.error.clone().map(|error| ("name-error", error)),
                None,
                [
                    Button::new("name-cancel")
                        .outline()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("name-confirm")
                        .primary()
                        .label(self.confirm)
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
