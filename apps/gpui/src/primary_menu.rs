use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::text;

use crate::assets::icon;

pub(crate) const SHOWN: bool = !cfg!(target_os = "macos");

pub(crate) struct PrimaryMenu {
    open: Option<Entity<PopupMenu>>,
    action_context: Option<FocusHandle>,
    _dismissed: Option<Subscription>,
}

struct PrimaryMenuGlobal(WeakEntity<PrimaryMenu>);

impl Global for PrimaryMenuGlobal {}

impl PrimaryMenu {
    pub(crate) fn new(cx: &mut Context<Self>) -> PrimaryMenu {
        cx.set_global(PrimaryMenuGlobal(cx.entity().downgrade()));
        PrimaryMenu {
            open: None,
            action_context: None,
            _dismissed: None,
        }
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.close(window, cx);
        } else {
            self.show(window, cx);
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = window.focused(cx);
        let menus: Vec<OwnedMenu> = crate::menu::menus(&crate::menu::menu_state(cx))
            .into_iter()
            .map(Menu::owned)
            .collect();
        self.action_context = focused.clone();
        let popup = PopupMenu::build(window, cx, move |menu, window, cx| {
            let menu = menu.accessibility_label(text::app::MENU).min_w(px(200.));
            let menu = match focused.clone() {
                Some(focused) => menu.action_context(focused),
                None => menu,
            };
            menus.into_iter().fold(menu, |menu, each| {
                let items = each.items;
                menu.submenu(each.name, window, cx, move |submenu, _, _| {
                    with_items(submenu, &items)
                })
            })
        });
        popup.read(cx).focus_handle(cx).focus(window, cx);
        self._dismissed = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close(window, cx),
        ));
        self.open = Some(popup);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self._dismissed = None;
        if let Some(focus) = self.action_context.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

fn with_items(menu: PopupMenu, items: &[OwnedMenuItem]) -> PopupMenu {
    items.iter().fold(menu, |menu, item| match item {
        OwnedMenuItem::Action {
            name,
            action,
            checked,
            disabled,
            ..
        } => menu.item(
            PopupMenuItem::new(name.clone())
                .action(action.boxed_clone())
                .checked(*checked)
                .disabled(*disabled),
        ),
        OwnedMenuItem::Separator => menu.separator(),
        OwnedMenuItem::Submenu(_) | OwnedMenuItem::SystemMenu(_) => menu,
    })
}

pub(crate) fn toggle(window: &mut Window, cx: &mut App) {
    if let Some(menu) = cx
        .try_global::<PrimaryMenuGlobal>()
        .and_then(|menu| menu.0.upgrade())
    {
        menu.update(cx, |menu, cx| menu.toggle(window, cx));
    }
}

impl Render for PrimaryMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.open.clone();
        crate::shell::over_title_bar(
            v_flex()
                .items_end()
                .child(
                    Button::new("primary-menu")
                        .ghost()
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .icon(icon("ellipsis-vertical"))
                        .accessibility_label(text::app::MENU)
                        .selected(open.is_some())
                        .tooltip_with_action(text::app::MENU, &crate::menu::ShowMenu, None)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
                )
                .when_some(open, |button, popup| {
                    button.child(
                        deferred(
                            anchored()
                                .anchor(Anchor::TopRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(div().occlude().top_1().child(popup)),
                        )
                        .with_priority(1),
                    )
                }),
        )
    }
}
