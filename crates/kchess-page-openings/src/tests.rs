use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Pixels};
use kchess_contracts::calls;
use kchess_contracts::types::{DescriptionBlock, OpeningDescription, PopularityMonth};
use kchess_ui_app::prefs::ViewPreference;
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::Color;

use super::{Action, OpeningChoice, OpeningsPage};

const KIESERITZKY: &str = "King's Gambit Accepted: Kieseritzky Gambit";

const KIESERITZKY_LINE: [&str; 9] = [
    "e2e4", "e7e5", "f2f4", "e5f4", "g1f3", "g7g5", "h2h4", "g5g4", "f3e5",
];

fn description() -> OpeningDescription {
    OpeningDescription {
        title: "Kieseritzky Gambit".into(),
        url: "https://en.wikibooks.org/wiki/Chess_Opening_Theory".into(),
        blocks: vec![
            DescriptionBlock {
                heading: false,
                text: "White gives a pawn for quick play.".into(),
            },
            DescriptionBlock {
                heading: true,
                text: "History".into(),
            },
        ],
        fetched_at: 0,
    }
}

fn year() -> Vec<PopularityMonth> {
    (1..=12)
        .map(|month| PopularityMonth {
            month: format!("2025-{month:02}"),
            share: 0.1,
            games: 100,
        })
        .collect()
}

impl OpeningsPage {
    fn preview_corners(&self, cx: &gpui_kit::App) -> Vec<(bool, gpui_kit::Corners<Pixels>)> {
        self.previews
            .kept()
            .map(|((_, in_card), board)| (*in_card, board.read(cx).state().corners))
            .collect()
    }

    fn kept_previews(&self) -> std::collections::BTreeMap<(String, bool), gpui_kit::EntityId> {
        self.previews
            .kept()
            .map(|(key, board)| (key.clone(), board.entity_id()))
            .collect()
    }
}

struct Openings {
    driver: PageWindow<OpeningsPage>,
    board: RecordingBoard,
}

impl std::ops::Deref for Openings {
    type Target = PageWindow<OpeningsPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Openings {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Openings {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::OpeningDescription>(Some(description()))
        .answer::<calls::OpeningPopularity>(year());
    app.cx().run_until_parked();
    let board = app.with_window(|_, cx| RecordingBoard::install(cx));
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1600.));
    let driver = PageWindow::open(app, script, size, OpeningsPage::new);
    let mut openings = Openings { driver, board };
    openings.show();
    openings
}

impl Openings {
    fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.wait(std::time::Duration::from_millis(200));
    }

    fn reveal(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for step in (0..40).map(|_| -300.).chain((0..80).map(|_| 300.)) {
            if self.visible(id.clone()) {
                return;
            }
            self.drawn(|window, cx| {
                let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
                window.scroll("openings", gpui_kit::ScrollDelta::Pixels(by), cx);
            });
        }
        panic!("{id:?} never came into view");
    }

    fn open_kieseritzky(&mut self) {
        self.click_label("Search openings");
        self.type_text("kieseritzky");
        self.click(format!("result-{KIESERITZKY}"));
        assert_eq!(self.label("opening-title").as_deref(), Some(KIESERITZKY));
    }

    fn set_recent(&mut self, choices: Vec<OpeningChoice>) {
        self.app.with_window(|_, cx| {
            kchess_ui_app::prefs::set(cx, ViewPreference::RecentOpenings(Some(choices)))
        });
        self.settle();
    }
}

fn choice(line: &str) -> OpeningChoice {
    OpeningChoice {
        name: line.to_string(),
        moves: line.split(' ').map(str::to_string).collect(),
    }
}

impl Openings {
    fn remake(&mut self) {
        self.reopen(None, OpeningsPage::new);
        self.show();
    }
}
