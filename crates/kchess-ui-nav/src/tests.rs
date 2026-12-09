//! The registry and the shell as a page reaches them, with stand-in pages and a stand-in shell.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::{
    AnyView, App, AppContext as _, Bounds, Context, FocusHandle, Focusable, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, TestAppContext, Window, canvas, div, px, size,
};

use crate::page::{
    NavGroup, Page, PageCommand, PageInfo, PageTab, PageView, Registered, TabInfo, register,
    set_registry, tab_places,
};
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PANEL_ZEN, PlayLayout};
use crate::sections::Section;
use crate::shell::{self, Navigator, Shell};
use crate::swipe::Direction;
use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};

const ORDER: [Page; 20] = [
    Page::Dashboard,
    Page::Computer,
    Page::Local,
    Page::Puzzles,
    Page::Practice,
    Page::Openings,
    Page::Books,
    Page::Analysis,
    Page::History,
    Page::Studies,
    Page::Database,
    Page::Editor,
    Page::Online,
    Page::Tournaments,
    Page::Watch,
    Page::Insights,
    Page::Friends,
    Page::Players,
    Page::Teams,
    Page::Settings,
];

gpui_kit::actions!(stand, [OpenLast]);

/// A page's two tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    One,
    Two,
}

impl PageTab for Tab {
    const ALL: &'static [Self] = &[Tab::One, Tab::Two];
    const KEPT: fn(&ViewPreferences) -> Option<&String> = |prefs| prefs.practice_tab.as_ref();
    const KEEP: fn(Option<String>) -> ViewPreference = ViewPreference::PracticeTab;

    fn info(self) -> TabInfo {
        let key = match self {
            Tab::One => "one",
            Tab::Two => "two",
        };
        TabInfo {
            key,
            label: key,
            title: key,
            icon: "circle",
            keywords: "",
        }
    }
}

/// The page at `N` in the sidebar's order, counting what it was asked to do. The first has tabs
/// Quick Pick goes to; the last is opened by an app-wide action.
struct Stand<const N: usize> {
    focus: FocusHandle,
    acted: usize,
    tab: Option<Tab>,
}

impl<const N: usize> Render for Stand<N> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl<const N: usize> Focusable for Stand<N> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<const N: usize> PageView for Stand<N> {
    const INFO: PageInfo = PageInfo {
        page: ORDER[N],
        label: "A page",
        short: "Page",
        icon: "circle",
        group: Some(NavGroup::Play),
        keywords: "",
    };
    type Action = std::convert::Infallible;

    fn create(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Stand {
            focus: cx.focus_handle(),
            acted: 0,
            tab: None,
        }
    }

    fn places(_: &App) -> Vec<PageCommand> {
        if N == 0 {
            tab_places::<Self, Tab>("stand", |page, tab, _, _| page.tab = Some(tab))
        } else {
            Vec::new()
        }
    }

    fn opened_by() -> Option<Box<dyn gpui_kit::Action>> {
        (N == 19).then(|| Box::new(OpenLast) as Box<dyn gpui_kit::Action>)
    }
}

static REGISTRY: [Registered; 20] = [
    register::<Stand<0>>(),
    register::<Stand<1>>(),
    register::<Stand<2>>(),
    register::<Stand<3>>(),
    register::<Stand<4>>(),
    register::<Stand<5>>(),
    register::<Stand<6>>(),
    register::<Stand<7>>(),
    register::<Stand<8>>(),
    register::<Stand<9>>(),
    register::<Stand<10>>(),
    register::<Stand<11>>(),
    register::<Stand<12>>(),
    register::<Stand<13>>(),
    register::<Stand<14>>(),
    register::<Stand<15>>(),
    register::<Stand<16>>(),
    register::<Stand<17>>(),
    register::<Stand<18>>(),
    register::<Stand<19>>(),
];

/// A shell that keeps what it was asked, over the app's made pages.
struct Kept {
    pages: RefCell<Option<crate::page::Pages>>,
    asked: RefCell<Vec<String>>,
}

impl Shell for Kept {
    fn open(&self, page: Page, window: &mut Window, cx: &mut App) {
        self.asked.borrow_mut().push(format!("open {page:?}"));
        if let Some(pages) = self.pages.borrow_mut().as_mut() {
            pages.choose(page, window, cx);
        }
    }

    fn current(&self, _: &App) -> Option<Page> {
        self.pages
            .borrow()
            .as_ref()
            .map(crate::page::Pages::current)
    }

    fn view(&self, page: Page, _: &App) -> Option<AnyView> {
        self.pages.borrow().as_ref()?.view_for(page)
    }

    fn made(&self, page: Page, window: &mut Window, cx: &mut App) -> Option<AnyView> {
        Some(
            self.pages
                .borrow_mut()
                .as_mut()?
                .made_view(page, window, cx),
        )
    }

    fn go(&self, direction: Direction, _: &mut Window, _: &mut App) {
        self.asked.borrow_mut().push(format!("go {direction}"));
    }
    fn choose_section(&self, section: Section, row: Option<&'static str>, _: &mut App) {
        self.asked
            .borrow_mut()
            .push(format!("section {section:?} {row:?}"));
    }
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A board page's row: a board column and a panel as the game pages size theirs, with what
/// `panel_width` said of the panel at the last frame and where the panel was drawn.
struct Row {
    layout: PlayLayout,
    max: Pixels,
    said: Rc<Cell<Pixels>>,
    drawn: Rc<Cell<Bounds<Pixels>>>,
}

impl Render for Row {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.layout.board_size(window);
        self.said
            .set(self.layout.panel_width(board, self.max, window));
        let drawn = Rc::clone(&self.drawn);
        let panel = div()
            .relative()
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(self.max)
            .h(px(40.))
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        let column = div().flex_none().w(board).h(board);
        self.layout.render("row", column, panel, window, cx)
    }
}

