//! What the pages' tests share: a shell holding one page.

use std::cell::RefCell;

use gpui_kit::{AnyView, App, Entity, Window};

use crate::page::{Page, PageView};
use crate::sections::Section;
use crate::shell::Shell;
use crate::swipe::Direction;

/// A shell holding only page `page`, which keeps what it was asked to open and shows the links
/// that name its page: how a page's test sees another page open it.
pub struct OnlyPage {
    page: Page,
    view: AnyView,
    /// How the page shows a link (`PageView::follow`), as the app's registry would.
    follow: fn(AnyView, crate::link::Link, &mut Window, &mut App),
    /// The pages opened, in order, Settings' categories chosen as `Settings:Accounts`, and the
    /// links followed as `History:PlayedGame("g")`.
    pub opened: RefCell<Vec<String>>,
}

impl OnlyPage {
    pub fn of<V: PageView>(view: Entity<V>) -> OnlyPage {
        OnlyPage {
            page: V::INFO.page,
            view: view.into(),
            follow: crate::page::follow_on::<V>,
            opened: RefCell::default(),
        }
    }
}

impl Shell for OnlyPage {
    fn open(&self, page: Page, _: &mut Window, _: &mut App) {
        self.opened.borrow_mut().push(format!("{page:?}"));
    }

    fn current(&self, _: &App) -> Option<Page> {
        Some(self.page)
    }

    fn view(&self, page: Page, _: &App) -> Option<AnyView> {
        (page == self.page).then(|| self.view.clone())
    }

    fn made(&self, page: Page, _: &mut Window, cx: &mut App) -> Option<AnyView> {
        self.view(page, cx)
    }

    fn go(&self, _: Direction, _: &mut Window, _: &mut App) {}

    /// Records the link, and has the page show it when the link names this page.
    fn follow(&self, link: crate::link::Link, window: &mut Window, cx: &mut App) {
        let page = link.page();
        self.opened.borrow_mut().push(format!("{page:?}:{link:?}"));
        if page == self.page {
            (self.follow)(self.view.clone(), link, window, cx);
        }
    }

    fn choose_section(&self, section: Section, _: Option<&'static str>, _: &mut App) {
        self.opened
            .borrow_mut()
            .push(format!("Settings:{section:?}"));
    }
}
