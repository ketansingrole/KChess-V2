//! The Practice page over a scripted core, in a shell holding only it (`PageWindow`), driven as
//! a person would: each tab drawn, its drill started, answered right and wrong, finished, and
//! what the page asked of the core read back. The app's end-to-end tests
//! (`apps/gpui/src/e2e/practice.rs`) drive the same over a real core.

mod drills;
mod guess;
mod mistakes;
mod repertoire;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{Library, RunKind, RunSaved, RunSummary};
use kchess_ui_board::analysis::{AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{PageTab as _, PageView as _};
use serde_json::json;

use super::{PracticePage, Tab};

/// What the analysis board was asked to open.
#[derive(Clone, Default)]
pub(super) struct Board(pub(super) Rc<RefCell<Vec<String>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Line(moves) => format!("line {}", moves.join(" ")),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => format!("study {study} {chapter} {}", moves.join(" ")),
            Open::Practise { game, items } => format!("practise {} {}", game.key, items.len()),
            _ => "something else".to_string(),
        };
        self.0.borrow_mut().push(opened);
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

/// The page as its tests drive it.
pub(super) struct Practice {
    driver: PageWindow<PracticePage>,
}

impl std::ops::Deref for Practice {
    type Target = PageWindow<PracticePage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Practice {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// A drill's saved runs: `best` as the best of `variant`.
pub(super) fn summary(kind: RunKind, variant: &str, best: f64) -> RunSummary {
    serde_json::from_value(json!({
        "kind": kind, "best": { variant: { "score": best, "playedAt": 0 } },
        "recent": [], "total": 1,
    }))
    .expect("a summary")
}

/// Practice at `tab`, shown, over a scripted core whose drills have no runs saved yet; `script`
/// says what else the core answers before the page is made.
pub(super) fn open(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    open_with(cx, tab, &Library::default(), script)
}

/// `open`, with the studies and the rest of `library` saved.
pub(super) fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    library: &Library,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::SetViewPreference>(())
        .on::<calls::RunSummary>(|call| Ok(summary(call.kind, "none", 0.)))
        .on::<calls::SaveRun>(|call| {
            Ok(RunSaved {
                summary: summary(call.run.kind, &call.run.variant, call.run.score),
                is_best: true,
            })
        });
    script(&core);
    app.with_window(|_, cx| {
        crate::studies::init(library, cx);
        tab.store(cx);
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size(), PracticePage::new);
    driver.show();
    Practice { driver }
}

impl Practice {
    /// Let `time` pass on GPUI's clock.
    pub(super) fn after(&mut self, time: Duration) {
        self.wait(time);
    }

    /// The tab shown.
    pub(super) fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }
}

/// Other pages open Practice at a tab, or at Guess the move with a game; each asks the shell
/// to open Practice. The command palette offers each tab.
#[gpui_kit::test]
fn other_pages_open_practice_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let (page, shell) = app.with_window(|window, cx| {
        // The Openings tab's trainer reads the studies.
        crate::studies::init(&Default::default(), cx);
        let page = cx.new(|cx| PracticePage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    let tab = app.with_window(|window, cx| {
        super::open_tab(Tab::Knight, window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Knight);
    let (tab, guessing) = app.with_window(|window, cx| {
        super::guess_moves("1. e4 e5 *", None, window, cx);
        (Tab::stored(cx), page.read(cx).guess().is_some())
    });
    assert_eq!((tab, guessing), (Tab::Guess, true));
    // Insights' endgames let go and tactics missed.
    let tab = app.with_window(|window, cx| {
        let positions = vec!["8/8/8/8/8/8/8/K6k w - - 0 1".to_string()];
        kchess_ui_nav::link::follow(Link::YourEndgames(positions), window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Endgames);
    let tab = app.with_window(|window, cx| {
        let query = kchess_contracts::types::InsightsQuery {
            account: "Nobody".into(),
            speed: None,
            rated: None,
            days: None,
            variant: None,
        };
        let tactic = kchess_contracts::types::MissedTactic::MissedFork;
        kchess_ui_nav::link::follow(Link::PractiseTactic { query, tactic }, window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Mistakes);
    // Openings' Train: the Openings tab on the opening's line.
    let (tab, opening, study) = app.with_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Sicilian Defense".into(),
            moves: vec!["e2e4".into(), "c7c5".into()],
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
        let prefs = crate::prefs::get(cx);
        (
            Tab::stored(cx),
            prefs.repertoire_opening.clone().map(|choice| choice.name),
            prefs.repertoire_study.clone(),
        )
    });
    assert_eq!(tab, Tab::Openings);
    assert_eq!(opening.as_deref(), Some("Sicilian Defense"));
    assert_eq!(study.as_deref(), Some("opening"));
    let opened = shell.opened.borrow();
    assert_eq!(
        opened[..2],
        [
            "Practice",
            r#"Practice:GuessMoves { pgn: "1. e4 e5 *", side: None }"#
        ]
    );
    assert!(
        opened[2].starts_with("Practice:YourEndgames("),
        "{opened:?}"
    );
    assert!(
        opened[3].starts_with("Practice:PractiseTactic {"),
        "{opened:?}"
    );
    assert!(
        opened[4].starts_with("Practice:TrainOpening("),
        "{opened:?}"
    );
    drop(opened);
    let places = app.with_window(|_, cx| PracticePage::places(cx).len());
    assert_eq!(places, Tab::ALL.len());
}

/// The tab bar switches tabs and keeps the choice; the trainers with a board of their own hide
/// the page's chrome (zen), and these four offer no actions.
#[gpui_kit::test]
fn the_tab_bar_switches_and_keeps_the_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Colors, |_| {});
    assert_eq!(page.tab(), Tab::Colors);
    assert!(!page.read_with(|page, cx| page.zen(cx)));
    for (index, tab) in Tab::ALL.iter().enumerate().take(4) {
        page.click(("practice-tabs", index));
        assert_eq!(page.tab(), *tab);
        assert_eq!(
            page.read_with(|page, cx| page.zen(cx)),
            *tab != Tab::Colors,
            "{tab:?}"
        );
        assert!(page.read_with(|page, cx| page.actions(cx)).is_empty());
    }
}
