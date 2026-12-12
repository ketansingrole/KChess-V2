use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::text;

use crate::assets::icon;

pub(crate) const SHOWN: bool = !cfg!(target_os = "macos");

pub(crate) const ALT_OPENS_MENU: bool = cfg!(target_os = "windows");

#[derive(Default)]
pub(crate) struct AltAlone {
    armed: bool,
}

impl AltAlone {
    pub(crate) fn modifiers(&mut self, modifiers: Modifiers) -> bool {
        let alt_alone = modifiers.alt
            && !modifiers.control
            && !modifiers.shift
            && !modifiers.platform
            && !modifiers.function;
        if alt_alone {
            self.armed = true;
            false
        } else if modifiers == Modifiers::default() {
            std::mem::take(&mut self.armed)
        } else {
            self.armed = false;
            false
        }
    }

    pub(crate) fn key(&mut self) {
        self.armed = false;
    }
}

pub(crate) struct PrimaryMenu {
    open: Option<Entity<PopupMenu>>,
    access: Vec<(char, Access)>,
    action_context: Option<FocusHandle>,
    _dismissed: Option<Subscription>,
}

enum Access {
    Menu(SharedString),
    Action(Box<dyn Action>),
}

pub(crate) fn access_keys(names: &[&str]) -> Vec<Option<usize>> {
    let mut taken: Vec<char> = Vec::new();
    let mut keys = vec![None; names.len()];
    let candidates = |name: &str, initials: bool| -> Vec<(usize, char)> {
        let mut after_space = true;
        name.char_indices()
            .filter_map(|(at, c)| {
                let initial = after_space;
                after_space = c == ' ';
                (c.is_ascii_alphanumeric() && (initial || !initials))
                    .then(|| (at, c.to_ascii_lowercase()))
            })
            .collect()
    };
    for initials in [true, false] {
        for (index, name) in names.iter().enumerate() {
            if keys[index].is_some() {
                continue;
            }
            if let Some((at, key)) = candidates(name, initials)
                .into_iter()
                .find(|(_, key)| !taken.contains(key))
            {
                taken.push(key);
                keys[index] = Some(at);
            }
        }
    }
    keys
}

fn key_at(name: &str, at: Option<usize>) -> Option<char> {
    at.and_then(|at| name[at..].chars().next())
        .map(|c| c.to_ascii_lowercase())
}

fn underlined(name: SharedString, at: Option<usize>) -> StyledText {
    let text = StyledText::new(name.clone());
    match at.and_then(|at| Some(at..at + name[at..].chars().next()?.len_utf8())) {
        Some(range) => text.with_highlights([(
            range,
            HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    ..UnderlineStyle::default()
                }),
                ..HighlightStyle::default()
            },
        )]),
        None => text,
    }
}

struct PrimaryMenuGlobal(WeakEntity<PrimaryMenu>);

impl Global for PrimaryMenuGlobal {}

impl PrimaryMenu {
    pub(crate) fn new(cx: &mut Context<Self>) -> PrimaryMenu {
        cx.set_global(PrimaryMenuGlobal(cx.entity().downgrade()));
        PrimaryMenu {
            open: None,
            access: Vec::new(),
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
        let focused = self.action_context_for(window, cx);
        let menus: Vec<OwnedMenu> = crate::menu::menus(&crate::menu::menu_state(cx))
            .into_iter()
            .map(Menu::owned)
            .collect();
        let names: Vec<&str> = menus.iter().map(|menu| menu.name.as_ref()).collect();
        self.access = access_keys(&names)
            .into_iter()
            .zip(&menus)
            .filter_map(|(at, menu)| {
                Some((key_at(&menu.name, at)?, Access::Menu(menu.name.clone())))
            })
            .collect();
        let popup = PopupMenu::build(window, cx, move |menu, window, cx| {
            let menu = menu.accessibility_label(text::app::MENU).min_w(px(200.));
            let menu = match focused.clone() {
                Some(focused) => menu.action_context(focused),
                None => menu,
            };
            menus.into_iter().fold(menu, |menu, each| {
                let items = each.items;
                menu.submenu(each.name, window, cx, move |submenu, _, _| {
                    with_items(submenu, &items).0
                })
            })
        });
        self.opened(popup, window, cx);
    }

    fn show_named(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.action_context_for(window, cx);
        let Some(shown) = crate::menu::menus(&crate::menu::menu_state(cx))
            .into_iter()
            .map(Menu::owned)
            .find(|menu| menu.name == name)
        else {
            return;
        };
        let mut access = Vec::new();
        let popup = PopupMenu::build(window, cx, |menu, _, _| {
            let menu = menu.accessibility_label(shown.name.clone()).min_w(px(200.));
            let menu = match focused {
                Some(focused) => menu.action_context(focused),
                None => menu,
            };
            let (menu, keys) = with_items(menu, &shown.items);
            access = keys;
            menu
        });
        self.access = access;
        self.opened(popup, window, cx);
    }

    fn action_context_for(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<FocusHandle> {
        let focused = match self.open.take() {
            Some(_) => self.action_context.take(),
            None => window.focused(cx),
        };
        self._dismissed = None;
        self.action_context = focused.clone();
        focused
    }

    fn opened(&mut self, popup: Entity<PopupMenu>, window: &mut Window, cx: &mut Context<Self>) {
        popup.read(cx).focus_handle(cx).focus(window, cx);
        self._dismissed = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close(window, cx),
        ));
        self.open = Some(popup);
        cx.notify();
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || keystroke.key.chars().count() != 1 {
            return;
        }
        let Some(key) = keystroke.key.chars().next().map(|c| c.to_ascii_lowercase()) else {
            return;
        };
        let Some(index) = self.access.iter().position(|(each, _)| *each == key) else {
            return;
        };
        cx.stop_propagation();
        match self.access.swap_remove(index).1 {
            Access::Menu(name) => self.show_named(&name, window, cx),
            Access::Action(action) => {
                self.close(window, cx);
                window.dispatch_action(action, cx);
            }
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.access.clear();
        self._dismissed = None;
        if let Some(focus) = self.action_context.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

fn with_items(menu: PopupMenu, items: &[OwnedMenuItem]) -> (PopupMenu, Vec<(char, Access)>) {
    let names: Vec<&str> = items
        .iter()
        .map(|item| match item {
            OwnedMenuItem::Action {
                name,
                disabled: false,
                ..
            } => name.as_ref(),
            _ => "",
        })
        .collect();
    let mut access = Vec::new();
    let menu = items
        .iter()
        .zip(access_keys(&names))
        .fold(menu, |menu, (item, at)| match item {
            OwnedMenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => {
                if let Some(key) = key_at(name, at) {
                    access.push((key, Access::Action(action.boxed_clone())));
                }
                let label = SharedString::from(name.clone());
                let shown = label.clone();
                menu.item(
                    PopupMenuItem::element(move |_, _| underlined(shown.clone(), at))
                        .accessibility_label(label)
                        .action(action.boxed_clone())
                        .checked(*checked)
                        .disabled(*disabled),
                )
            }
            OwnedMenuItem::Separator => menu.separator(),
            OwnedMenuItem::Submenu(_) | OwnedMenuItem::SystemMenu(_) => menu,
        });
    (menu, access)
}

pub(crate) fn show_named(name: &str, window: &mut Window, cx: &mut App) {
    if let Some(menu) = cx
        .try_global::<PrimaryMenuGlobal>()
        .and_then(|menu| menu.0.upgrade())
    {
        menu.update(cx, |menu, cx| menu.show_named(name, window, cx));
    }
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
                                .child(
                                    div()
                                        .occlude()
                                        .top_1()
                                        .on_key_down(cx.listener(Self::pressed))
                                        .child(popup),
                                ),
                        )
                        .with_priority(1),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{AltAlone, access_keys, key_at};
    use gpui_kit::Modifiers;

    fn keys(names: &[&str]) -> String {
        names
            .iter()
            .zip(access_keys(names))
            .map(|(name, at)| key_at(name, at).unwrap_or('-'))
            .collect()
    }

    #[test]
    fn each_item_takes_a_letter_of_its_own_word_initials_first() {
        assert_eq!(
            keys(&["File", "Edit", "View", "Go", "Window", "Help"]),
            "fevgwh"
        );
        assert_eq!(
            keys(&["Cut", "Copy", "Paste", "Select All", "Find…"]),
            "copsf"
        );
        assert_eq!(
            keys(&["About KChess", "", "KChess Help", "Keyboard Shortcuts"]),
            "a-ks"
        );
    }

    #[test]
    fn alt_pressed_and_released_alone_opens_the_menu() {
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let mut alone = AltAlone::default();
        assert!(!alone.modifiers(alt));
        assert!(alone.modifiers(Modifiers::default()));
        assert!(!alone.modifiers(alt));
        alone.key();
        assert!(!alone.modifiers(Modifiers::default()));
        assert!(!alone.modifiers(alt));
        assert!(!alone.modifiers(Modifiers { shift: true, ..alt }));
        assert!(!alone.modifiers(Modifiers::default()));
    }
}
