use super::*;
use crate::space;
use crate::theme::font;

pub(crate) fn dialog_entrance(window: &Window) -> gpui_kit::component::dialog::DialogEntrance {
    use gpui_kit::component::dialog::DialogEntrance;
    if window.last_input_was_keyboard() {
        DialogEntrance::None
    } else {
        DialogEntrance::FadeSlide
    }
}

pub fn open_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(
        gpui_kit::component::dialog::Dialog,
        &mut Window,
        &mut App,
    ) -> gpui_kit::component::dialog::Dialog
    + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    let entrance = dialog_entrance(window);
    window.open_dialog(cx, move |dialog, window, cx| {
        build(dialog.entrance(entrance).centered(), window, cx)
    });
}

pub fn open_alert_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(
        gpui_kit::component::dialog::AlertDialog,
        &mut Window,
        &mut App,
    ) -> gpui_kit::component::dialog::AlertDialog
    + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    let entrance = dialog_entrance(window);
    window.open_alert_dialog(cx, move |dialog, window, cx| {
        build(dialog.entrance(entrance).centered(), window, cx)
    });
}

pub fn confirm_danger(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    ok: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) + 'static,
) {
    confirm(
        window,
        cx,
        gpui_kit::component::button::ButtonVariant::Danger,
        title,
        description,
        (ok, text::CANCEL),
        act,
    );
}

pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    variant: gpui_kit::component::button::ButtonVariant,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    (ok, cancel): (impl Into<SharedString>, impl Into<SharedString>),
    act: impl Fn(&mut Window, &mut App) + 'static,
) {
    ask(
        window,
        cx,
        Question {
            title: title.into(),
            description: description.into(),
            ok: ok.into(),
            variant,
            cancel: cancel.into(),
        },
        act,
        |_, _| {},
    );
}

pub struct Question {
    pub title: SharedString,
    pub description: SharedString,
    pub ok: SharedString,
    pub variant: gpui_kit::component::button::ButtonVariant,
    pub cancel: SharedString,
}

pub fn return_confirms(variant: gpui_kit::component::button::ButtonVariant) -> bool {
    !matches!(variant, gpui_kit::component::button::ButtonVariant::Danger)
}

pub fn ask(
    window: &mut Window,
    cx: &mut App,
    question: Question,
    on_ok: impl Fn(&mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::dialog::DialogFooter;
    let (on_ok, on_cancel) = (std::rc::Rc::new(on_ok), std::rc::Rc::new(on_cancel));
    let question = std::rc::Rc::new(question);
    open_alert_dialog(window, cx, move |dialog, _, cx| {
        let palette = *cx.global::<Palette>();
        let confirms = return_confirms(question.variant);
        let cancel_button = Button::new("cancel")
            .label(question.cancel.clone())
            .on_click({
                let on_cancel = on_cancel.clone();
                move |_, window, cx| {
                    window.close_dialog(cx);
                    on_cancel(window, cx);
                }
            });
        let ok_button = Button::new("ok")
            .label(question.ok.clone())
            .with_variant(question.variant)
            .on_click({
                let on_ok = on_ok.clone();
                move |_, window, cx| {
                    window.close_dialog(cx);
                    on_ok(window, cx);
                }
            });
        dialog
            .title(question.title.clone())
            .description(question.description.clone())
            .footer(DialogFooter::new().child(dialog_footer(
                None,
                None,
                [
                    cancel_button.into_any_element(),
                    ok_button.into_any_element(),
                ],
                &palette,
            )))
            .on_ok({
                let (on_ok, on_cancel) = (on_ok.clone(), on_cancel.clone());
                move |_, window, cx| {
                    if confirms {
                        on_ok(window, cx);
                    } else {
                        on_cancel(window, cx);
                    }
                    true
                }
            })
            .on_cancel({
                let on_cancel = on_cancel.clone();
                move |_, window, cx| {
                    on_cancel(window, cx);
                    true
                }
            })
    });
}

pub fn platform_order<T>(buttons: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut buttons: Vec<T> = buttons.into_iter().collect();
    if cfg!(target_os = "windows") {
        buttons.reverse();
    }
    buttons
}

pub fn dialog_footer(
    error: Option<(&'static str, SharedString)>,
    leading: Option<AnyElement>,
    buttons: impl IntoIterator<Item = AnyElement>,
    palette: &Palette,
) -> Div {
    h_flex()
        .w_full()
        .items_center()
        .gap(space::S)
        .children(leading)
        .child(div().flex_1().min_w_0().children(error.map(|(id, error)| {
            div()
                .id(id)
                .test_support()
                .aria_label(error.clone())
                .relative()
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(live_region(
                    SharedString::from(format!("{id}-spoken")),
                    error.clone(),
                ))
                .child(error)
        })))
        .children(platform_order(buttons))
}
