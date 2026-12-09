//! What holds still: a page's content keeps its place when its state changes under the
//! pointer, so the next click lands where the person aimed it (stepping back through a game's
//! moves, a load finishing, a status line changing).

use std::collections::BTreeMap;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, AppContext as _, Bounds, ElementId, Pixels, Point, Role, Window, px, size};

use crate::pages::Page;
use kchess_ui_nav::page::PageTab;

use super::{Harness, SIZES};

/// Where `ids` are now, each by its element id.
fn places(app: &mut Harness, ids: &[ElementId]) -> Vec<Bounds<Pixels>> {
    app.with_window(|window, _| {
        ids.iter()
            .map(|id| window.find(id.clone()).bounds())
            .collect()
    })
}

/// The board and the game's first `moves` in the move list, which a person steps through.
fn game_ids(moves: usize) -> Vec<ElementId> {
    std::iter::once("chess-board".into())
        .chain((0..moves).map(|ply| ("move", ply).into()))
        .collect()
}

/// Step back, to the start and to the game again, checking `ids` hold their place throughout.
fn stepping_back_holds_still(app: &mut Harness, ids: &[ElementId]) {
    stepping_holds_still(app, ids, &["chevron-left", "skip-back", "skip-forward"]);
}

/// Take `steps` through the moves, ending at the game's last, checking `ids` hold their place
/// after each, at the window sizes that put the move list beside the board.
fn stepping_holds_still(app: &mut Harness, ids: &[ElementId], steps: &[&'static str]) {
    for (width, height) in &SIZES[1..] {
        app.cx
            .simulate_window_resize(app.window, size(px(*width), px(*height)));
        app.settle();
        let live = places(app, ids);
        for &step in steps {
            app.click(step);
            app.settle();
            assert_eq!(
                places(app, ids),
                live,
                "the page moved after {step} at {width}×{height}"
            );
        }
    }
}

/// Turn voice on and off on `page` (`open` shows it), its Voice button holding its place under
/// the pointer while the bar fills in beside it (here with the error a test machine's missing
/// speech model gives, and Try again).
fn voice_holds_still(app: &mut Harness, page: &str, open: fn(&mut Harness), bar: &'static str) {
    let button: ElementId = (bar, 0usize).into();
    for (width, height) in &SIZES[1..] {
        app.cx
            .simulate_window_resize(app.window, size(px(*width), px(*height)));
        open(app);
        app.find(button.clone());
        app.settle();
        let ids = [button.clone()];
        let off = places(app, &ids);
        app.click(button.clone());
        app.find((bar, 2usize));
        app.settle();
        assert_eq!(
            places(app, &ids),
            off,
            "{page}'s Voice moved once on at {width}×{height}"
        );
        app.click(button.clone());
        app.settle();
        assert_eq!(
            places(app, &ids),
            off,
            "{page}'s Voice moved once off at {width}×{height}"
        );
    }
}

/// Where each element in the window is drawn, by its path; toasts left out, which slide in over
/// the page.
fn drawn(window: &Window) -> BTreeMap<String, Point<Pixels>> {
    window
        .elements()
        .into_iter()
        .map(|element| (format!("{:?}", element.path()), element.bounds().origin))
        .filter(|(path, _)| !path.contains("ToastStack"))
        .collect()
}

/// Do `act` and return the first frame after it, drawn at once, as a person sees it, before any
/// frame callback runs.
fn first_frame(
    app: &mut Harness,
    act: impl FnOnce(&mut Window, &mut App),
) -> BTreeMap<String, Point<Pixels>> {
    app.cx
        .update_window(app.window, |_, window, cx| {
            act(window, cx);
            super::draw(window, cx);
            drawn(window)
        })
        .expect("the main window is open")
}

/// Where the elements of `first` have moved to once the window has settled, each named by
/// `what`.
fn moved_since(
    app: &mut Harness,
    first: &BTreeMap<String, Point<Pixels>>,
    what: &str,
) -> Vec<String> {
    app.settle();
    let settled = app.with_window(|window, _| drawn(window));
    let viewport = app.with_window(|window, _| window.viewport_size());
    first
        .iter()
        .filter_map(|(path, origin)| {
            let to = settled.get(path).filter(|to| *to != origin)?;
            let id: String = path.chars().rev().take(60).collect::<String>();
            let id: String = id.chars().rev().collect();
            Some(format!(
                "{what} at {}×{}: {origin:?} → {to:?} …{id}",
                viewport.width, viewport.height
            ))
        })
        .collect()
}

/// What keeps a tab as its page's tab.
type KeepTab = Box<dyn Fn(&mut App)>;

/// A page as the first-frame tests open it: at the tab it was left on, or at `tab`.
struct Opening {
    page: Page,
    /// The tab's name, and what keeps it as the page's tab.
    tab: Option<(&'static str, KeepTab)>,
}

impl Opening {
    fn name(&self) -> String {
        match &self.tab {
            Some((tab, _)) => format!("{}'s {tab} tab", self.page.info().label),
            None => self.page.info().label.to_string(),
        }
    }

    /// Opens the page, at its tab, in one update: the next frame is its first.
    fn open(&self, window: &mut Window, cx: &mut App) {
        if let Some((_, keep)) = &self.tab {
            keep(cx);
        }
        crate::shell::open(self.page, window, cx);
    }
}

/// Every page whose first frame is checked, not Settings, which opens as a dialog and slides in;
/// Practice and Puzzles at each of their tabs, whose boards sit under a row of tabs that takes
/// two lines in a narrower window.
fn checked_openings() -> Vec<Opening> {
    fn tabs<T: PageTab>(page: Page) -> Vec<Opening> {
        T::ALL
            .iter()
            .map(|&tab| Opening {
                page,
                tab: Some((
                    tab.info().label,
                    Box::new(move |cx: &mut App| tab.store(cx)),
                )),
            })
            .collect()
    }
    Page::all()
        .filter(|&page| page != Page::Settings)
        .flat_map(|page| match page {
            Page::Practice => tabs::<kchess_page_practice::Tab>(page),
            Page::Puzzles => tabs::<kchess_page_puzzles::Tab>(page),
            _ => vec![Opening { page, tab: None }],
        })
        .collect()
}

/// Leaves the page `opening` opens, when it shows, so opening it is opening it again.
fn leave(app: &mut Harness, opening: &Opening) {
    if app.cx.update(|cx| crate::shell::current_page(cx)) == Some(opening.page) {
        app.with_window(|window, cx| crate::shell::open(Page::Dashboard, window, cx));
        app.settle();
    }
}

/// Where the elements of each page's first frame have moved to once the page has settled.
fn moved_after_first_frame(app: &mut Harness, opening: &Opening, moved: &mut Vec<String>) {
    leave(app, opening);
    let first = first_frame(app, |window, cx| opening.open(window, cx));
    moved.extend(moved_since(app, &first, &opening.name()));
}

/// The showcase account signed in, its games synced and Your games made from them. Your games
/// is written in the background a little after the sync ends (`gamedb::own`'s `QUIET`); a page
/// opened before it lands would show what it offers from it (Practice → Repertoire's From games)
/// a frame later, on a slow machine only (macOS CI, 2026-11-25). Each page here is checked
/// against its own loading, in a world that is not changing under it.
fn showcase(cx: &mut gpui_kit::TestAppContext) -> (Harness, super::fake_lichess::Handle) {
    let (mut app, lichess) = Harness::signed_in_showcase(cx);
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    (app, lichess)
}

/// Open every page for the first time at `width`×`height`, its data loading as it shows.
fn first_openings_hold_still(cx: &mut gpui_kit::TestAppContext, (width, height): (f32, f32)) {
    let (mut app, _lichess) = showcase(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(width), px(height)));
    app.settle();
    let mut moved = Vec::new();
    // Home is open from the start.
    for opening in checked_openings() {
        if opening.page != Page::Dashboard {
            moved_after_first_frame(&mut app, &opening, &mut moved);
        }
    }
    assert!(
        moved.is_empty(),
        "moved after their first frame:\n  {}",
        moved.join("\n  ")
    );
}

/// Opens each of `openings` at `sizes.0`, then again after the window changed to `sizes.1`,
/// and back: each first frame after the change is laid out for the window it opens in.
fn reopenings_hold_still(
    app: &mut Harness,
    openings: &[Opening],
    sizes: [(f32, f32); 2],
) -> Vec<String> {
    let mut moved = Vec::new();
    for (was, now) in [(sizes[0], sizes[1]), (sizes[1], sizes[0])] {
        app.cx
            .simulate_window_resize(app.window, size(px(was.0), px(was.1)));
        for opening in openings {
            leave(app, opening);
            app.with_window(|window, cx| opening.open(window, cx));
            app.settle();
        }
        app.cx
            .simulate_window_resize(app.window, size(px(now.0), px(now.1)));
        app.settle();
        // Each page last drawn at the other size, its own measures from then.
        for opening in openings {
            moved_after_first_frame(app, opening, &mut moved);
        }
    }
    moved
}

/// Short windows, where a board under a page's tabs is as large as the height left under them,
/// and Practice's tabs take one line in the wider and two in the narrower: its boards and
/// Puzzles' were sized for the whole page, or for the tabs' rows at the other width, and moved
/// once laid out (Coordinates' 16px).
const SHORT: [(f32, f32); 2] = [(1920., 760.), (1320., 760.)];

/// How tall the tabs `id` of the page open now are, from the first's top to the last's foot.
fn tab_row_height(app: &mut Harness, id: &'static str, count: usize) -> Pixels {
    app.with_window(|window, _| {
        let first = window.find(ElementId::NamedInteger(id.into(), 0)).bounds();
        let last = window
            .find(ElementId::NamedInteger(id.into(), count as u64 - 1))
            .bounds();
        last.bottom() - first.top()
    })
}

/// The tabs within each page, other than the sidebar's own: their ids and names.
fn page_tabs(app: &mut Harness) -> Vec<(ElementId, String)> {
    app.with_window(|window, _| {
        let sidebar = window
            .try_find("sidebar")
            .map_or(px(0.), |sidebar| sidebar.bounds().right());
        window
            .elements()
            .into_iter()
            .filter(|e| e.role() == Some(Role::Tab) && e.visible() && e.bounds().left() >= sidebar)
            .filter_map(|e| {
                let id = e.path().last()?.clone();
                Some((id, e.label().unwrap_or_default().to_string()))
            })
            .collect()
    })
}

/// Open each tab of every page for the first time at `width`×`height`, its data loading as it
/// shows.
fn first_tabs_hold_still(cx: &mut gpui_kit::TestAppContext, (width, height): (f32, f32)) {
    let (mut app, _lichess) = showcase(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(width), px(height)));
    let mut moved = Vec::new();
    let mut opened = 0;
    for page in Page::all().filter(|&page| page != Page::Settings) {
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        app.settle();
        for (id, name) in page_tabs(&mut app) {
            // A tab may have left the page: Analysis board's tabs change with what it shows.
            if app.cx.update(|cx| crate::shell::current_page(cx)) != Some(page) {
                app.with_window(|window, cx| crate::shell::open(page, window, cx));
                app.settle();
            }
            if app.with_window(|window, _| window.try_find(id.clone()).is_none()) {
                continue;
            }
            let first = first_frame(&mut app, |window, cx| window.click(id.clone(), cx));
            moved.extend(moved_since(
                &mut app,
                &first,
                &format!("{}'s {name} tab", page.info().label),
            ));
            opened += 1;
        }
    }
    assert!(opened > 20, "only {opened} tabs found");
    assert!(
        moved.is_empty(),
        "moved after their first frame:\n  {}",
        moved.join("\n  ")
    );
}

/// The views notified while the window drew its next frame, each once, with where from.
fn notified_while_drawing(app: &mut Harness, what: &str, found: &mut Vec<String>) {
    app.settle();
    let notified = app
        .cx
        .update_window(app.window, |_, window, cx| {
            super::draw(window, cx);
            window.views_notified_while_drawing()
        })
        .expect("the main window is open");
    for (_, from) in notified {
        let line = format!("{what}:\n    {from}");
        if !found.contains(&line) {
            found.push(line);
        }
    }
}

/// Every page and each of its tabs at `width`×`height`, and each Settings section with
/// `settings` (its sections are listed only in a wide window).
fn nothing_notifies_while_drawing(
    cx: &mut gpui_kit::TestAppContext,
    (width, height): (f32, f32),
    settings: bool,
) {
    let (mut app, _lichess) = showcase(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(width), px(height)));
    app.with_window(|window, _| window.record_views_notified_while_drawing(true));
    let mut found = Vec::new();
    for page in Page::all().filter(|&page| page != Page::Settings) {
        let label = page.info().label;
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        notified_while_drawing(&mut app, label, &mut found);
        for (id, name) in page_tabs(&mut app) {
            if app.cx.update(|cx| crate::shell::current_page(cx)) != Some(page) {
                app.with_window(|window, cx| crate::shell::open(page, window, cx));
                app.settle();
            }
            if app.with_window(|window, _| window.try_find(id.clone()).is_none()) {
                continue;
            }
            app.with_window(|window, cx| window.click(id.clone(), cx));
            notified_while_drawing(&mut app, &format!("{label}'s {name} tab"), &mut found);
        }
    }
    for section in crate::pages::settings::Section::ALL
        .into_iter()
        .filter(|_| settings)
    {
        app.open_settings(section.label());
        notified_while_drawing(
            &mut app,
            &format!("Settings › {}", section.label()),
            &mut found,
        );
    }
    assert!(
        found.is_empty(),
        "drawn again in the next frame, as a frame notified them:\n  {}",
        found.join("\n  ")
    );
}

