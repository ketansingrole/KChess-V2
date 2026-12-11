use std::rc::Rc;

use gpui_kit::*;

use crate::link::Link;
use crate::page::{Page, PageView};
use crate::sections::Section;
use crate::swipe::Direction;

pub const TOPBAR_HEIGHT: Pixels = px(52.);

pub trait Shell {
    fn open(&self, page: Page, window: &mut Window, cx: &mut App);
    fn current(&self, cx: &App) -> Option<Page>;
    fn view(&self, page: Page, cx: &App) -> Option<AnyView>;
    fn made(&self, page: Page, window: &mut Window, cx: &mut App) -> Option<AnyView>;
    fn go(&self, direction: Direction, window: &mut Window, cx: &mut App);
    fn choose_section(&self, section: Section, row: Option<&'static str>, cx: &mut App);
    fn follow(&self, link: Link, window: &mut Window, cx: &mut App) {
        let page = link.page();
        self.open(page, window, cx);
        if let Some(view) = self.view(page, cx) {
            crate::page::follow(page, view, link, window, cx);
        }
    }
}

#[derive(Clone)]
pub struct Navigator(pub Rc<dyn Shell>);

impl Global for Navigator {}

pub(crate) fn current_shell(cx: &App) -> Option<Rc<dyn Shell>> {
    shell(cx)
}

fn shell(cx: &App) -> Option<Rc<dyn Shell>> {
    cx.try_global::<Navigator>()
        .map(|Navigator(shell)| shell.clone())
}

pub fn open(page: Page, window: &mut Window, cx: &mut App) {
    if let Some(shell) = shell(cx) {
        shell.open(page, window, cx);
    }
}

pub fn open_settings(section: Section, window: &mut Window, cx: &mut App) {
    open(Page::Settings, window, cx);
    if let Some(shell) = shell(cx) {
        shell.choose_section(section, None, cx);
    }
}

pub fn open_settings_at(section: Section, row: &'static str, window: &mut Window, cx: &mut App) {
    open(Page::Settings, window, cx);
    if let Some(shell) = shell(cx) {
        shell.choose_section(section, Some(row), cx);
    }
}

pub fn current_page(cx: &App) -> Option<Page> {
    shell(cx)?.current(cx)
}

pub fn go(direction: Direction, window: &mut Window, cx: &mut App) {
    if let Some(shell) = shell(cx) {
        shell.go(direction, window, cx);
    }
}

pub fn show<V: PageView>(
    window: &mut Window,
    cx: &mut App,
    act: impl FnOnce(&mut V, &mut Window, &mut Context<V>),
) {
    open(V::PAGE, window, cx);
    if let Some(page) = view::<V>(cx) {
        page.update(cx, |page, cx| act(page, window, cx));
    }
}

pub fn view<V: PageView>(cx: &App) -> Option<Entity<V>> {
    shell(cx)?.view(V::PAGE, cx)?.downcast().ok()
}

pub fn made<V: PageView>(window: &mut Window, cx: &mut App) -> Option<Entity<V>> {
    shell(cx)?.made(V::PAGE, window, cx)?.downcast().ok()
}

pub fn keeping_keys_since(
    asked: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
    show: impl FnOnce(&mut Window, &mut App),
) {
    use gpui_kit::component::WindowExt as _;
    let now = window.focused(cx);
    show(window, cx);
    if let Some(now) = now.filter(|now| asked.as_ref() != Some(now))
        && !window.has_active_dialog(cx)
    {
        window.focus(&now, cx);
    }
}
