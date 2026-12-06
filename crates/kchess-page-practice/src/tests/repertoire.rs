//! The Openings tab's repertoire trainer: with nothing to drill, a repertoire made from your
//! games; a study's line drilled by dragging its moves, a wrong move told what was expected, the
//! answer shown and the mistakes forgotten (and brought back); a named opening drilled and saved
//! as a study; and the repertoire checked against the databases and your games.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{
    ClearedMisses, DatabaseInfo, DatabaseSource, GameDbRepertoireBuilt, GameDbRepertoireCheck,
    GameDbRepertoireGames, GameDbRepertoireGap, GameDbRepertoireMove, GameDbStatus, GameDbVerdict,
    Keyed, Library, ProfileArea, StudyCommandResult,
};
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::{Practice, open, open_with};
use crate::Tab;
use crate::repertoire::RepertoireAction;

/// Long enough for the other side's reply, or the next line, to come.
const REPLY: Duration = Duration::from_secs(2);

/// What the analysis board was asked to open.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Vec<String>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Line(moves) => format!("line {}", moves.join(" ")),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => format!("study {study} {chapter} {}", moves.join(" ")),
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

/// A study of one chapter: the Italian's first moves, a comment on Nf3.
fn italian() -> Library {
    serde_json::from_value(json!({
        "studies": [{
            "id": "s1", "name": "Italian", "pgn": "", "updatedAt": 1,
            "chapters": [
                { "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 {Develops} Nc6 3. Bc4" },
                { "id": "c2", "name": "Other", "pgn": "1. d4 d5" },
            ],
        }],
        "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
        "repertoireMisses": {}, "repertoireSchedule": {},
    }))
    .expect("a library")
}

fn database(id: &str, source: DatabaseSource, player: Option<&str>) -> DatabaseInfo {
    serde_json::from_value(json!({
        "id": id, "name": format!("{id} games"), "source": source, "games": 10, "bytes": 1024,
        "updatedAt": 0, "indexDepth": 0,
        "player": player.map(|username| json!({ "site": "lichess", "username": username })),
    }))
    .expect("a database")
}

/// The core lists `databases` now, as after a change elsewhere.
fn list(page: &mut Practice, databases: Vec<DatabaseInfo>) {
    page.script.answer::<calls::GameDbStatus>(GameDbStatus {
        databases,
        busy: false,
    });
    let script = page.script.clone();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
}

/// The trainer's answers: the misses and schedule (none), and what moves and lines record.
fn repertoire_core(script: &kchess_ui_app::scripted::Script) {
    script
        .answer::<calls::PracticeLibrary>(Library::default())
        .on::<calls::RecordRepertoireMiss>(|call| {
            let fen = (call.fen.0, serde_json::Number::from(1));
            Ok(Keyed(vec![(call.key.0, Keyed(vec![fen]))]))
        })
        .answer::<calls::ReviewRepertoireLine>(Default::default())
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: Vec::new(),
            busy: false,
        });
}

impl Practice {
    /// The trainer's banner: its title and detail.
    fn feedback(&mut self) -> Option<(String, String)> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find("status-banner").map(|banner| {
                (
                    banner.label().unwrap_or_default().to_string(),
                    banner.description().unwrap_or_default().to_string(),
                )
            })
        })
    }

    fn feedback_title(&mut self) -> String {
        self.feedback().expect("feedback").0
    }

    fn actions(&mut self) -> Vec<crate::Action> {
        self.read_with(|page, cx| page.actions(cx))
    }
}

/// With nothing to drill, the tab offers the Openings and Studies pages, and a repertoire made
/// from your games: none of them as that side says so; made, it is saved as a study and drilled.
#[gpui_kit::test]
fn with_nothing_to_drill_a_repertoire_is_made_from_your_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Openings, repertoire_core);
    assert!(page.shows("browse-openings"));
    assert!(
        !page.shows("repertoire-from-games"),
        "no games to make one from"
    );
    page.click("browse-openings");
    page.click("open-studies");
    assert_eq!(page.opened()[..], ["Openings", "Studies"]);

    list(&mut page, vec![database("own", DatabaseSource::Own, None)]);
    page.script
        .answer::<calls::GameDbRepertoireBuild>(GameDbRepertoireBuilt {
            games: 0,
            moves: 0,
            pgn: String::new(),
        });
    page.click("repertoire-from-games");
    page.click_label("Your games as Black");
    let built = page.script.calls::<calls::GameDbRepertoireBuild>();
    assert_eq!(built[0][0], "black");
    assert_eq!(built[0][1], "own");
    assert_eq!(
        page.script.count::<calls::StudyCommand>(),
        0,
        "nothing to save"
    );

    let saved = italian().studies;
    page.script
        .answer::<calls::GameDbRepertoireBuild>(GameDbRepertoireBuilt {
            games: 12,
            moves: 5,
            pgn: "1. e4 e5 *".into(),
        })
        .answer::<calls::StudyCommand>(StudyCommandResult {
            id: Some("s1".into()),
            conflict: None,
            removed: None,
            studies: saved,
            order: None,
        });
    page.wait(Duration::from_secs(10));
    page.click("repertoire-from-games");
    page.click_label("Your games as White");
    let command = page.script.calls::<calls::StudyCommand>();
    assert_eq!(command.len(), 1);
    assert_eq!(command[0][0]["name"], "Your games as White");
    let prefs = page.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(prefs.repertoire_color.as_deref(), Some("white"));
    assert_eq!(prefs.repertoire_study.as_deref(), Some("s1"));
    assert!(
        page.opened()
            .contains(&r#"Practice:TrainStudy("s1")"#.to_string())
    );
    assert!(page.shows("repertoire-panel"), "drilling the new study");
}

/// A making that fails, or a repertoire that cannot be saved, is logged and nothing is drilled.
#[gpui_kit::test]
fn a_repertoire_that_cannot_be_made_or_saved_is_logged(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Openings, repertoire_core);
    list(&mut page, vec![database("own", DatabaseSource::Own, None)]);
    page.script
        .fail::<calls::GameDbRepertoireBuild>("the database is locked");
    let before = kchess_ui_app::tests::logged_in("repertoire");
    page.click("repertoire-from-games");
    page.click_label("Your games as White");
    assert_eq!(kchess_ui_app::tests::logged_in("repertoire"), before + 1);
    assert_eq!(page.script.count::<calls::StudyCommand>(), 0);

    page.script
        .answer::<calls::GameDbRepertoireBuild>(GameDbRepertoireBuilt {
            games: 3,
            moves: 4,
            pgn: "1. e4 e5 *".into(),
        })
        .fail::<calls::StudyCommand>("the disk is full");
    page.wait(Duration::from_secs(10));
    page.click("repertoire-from-games");
    page.click_label("Your games as White");
    assert_eq!(page.script.count::<calls::StudyCommand>(), 1);
    assert_eq!(kchess_ui_app::tests::logged_in("repertoire"), before + 2);
    assert!(page.shows("browse-openings"), "nothing to drill still");
    assert!(
        !page
            .opened()
            .iter()
            .any(|opened| opened.contains("TrainStudy"))
    );
}

/// A study's line drilled as White: a move of the repertoire is right and the reply comes; a
/// move outside it is told what was expected and kept as a miss; Show move draws the answer; the
/// line ends and the next starts. Forget mistakes forgets the misses and Undo brings them back.
#[gpui_kit::test]
fn a_study_line_is_drilled_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), |script| {
        repertoire_core(script);
        script
            .answer::<calls::ClearRepertoireMisses>(ClearedMisses {
                misses: Keyed::default(),
                removed: Keyed(vec![("fen".into(), serde_json::Number::from(1))]),
            })
            .on::<calls::RestoreRepertoireMisses>(|call| {
                let fen = ("fen".to_string(), serde_json::Number::from(1));
                Ok(Keyed(vec![(call.key.0, Keyed(vec![fen]))]))
            });
    });
    page.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::TrainStudy("s1".into()), window, cx);
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireChapter(Some("c1".into())),
        );
    });
    assert!(page.shows_label("Chapter"), "two chapters to choose from");
    assert_eq!(page.feedback_title(), "New line");
    assert_eq!(
        page.actions(),
        [
            crate::Action::Repertoire(RepertoireAction::ShowMove),
            crate::Action::Repertoire(RepertoireAction::Restart),
        ]
    );

    page.drag_square("e2", "e4", true);
    assert_eq!(page.feedback_title(), "e4 ✓");
    page.wait(REPLY);
    page.drag_square("d2", "d4", true);
    let (title, detail) = page.feedback().expect("told");
    assert_eq!(title, "Not in your repertoire");
    assert_eq!(detail, "Expected Nf3");
    assert_eq!(page.script.count::<calls::RecordRepertoireMiss>(), 1);
    assert!(page.enabled("forget-mistakes"));

    page.click("show-move");
    page.drag_square("g1", "f3", true);
    assert_eq!(page.feedback_title(), "Nf3 ✓");
    page.wait(REPLY);
    page.drag_square("f1", "c4", true);
    assert_eq!(page.feedback_title(), "End of this line");
    let reviewed = page.script.calls::<calls::ReviewRepertoireLine>();
    assert_eq!(reviewed.len(), 1);
    assert_eq!(
        reviewed[0][2], false,
        "a line with a miss is answered wrong"
    );
    page.wait(REPLY);
    assert_eq!(page.feedback_title(), "New line");

    page.click("forget-mistakes");
    assert_eq!(page.script.count::<calls::ClearRepertoireMisses>(), 1);
    assert!(!page.enabled("forget-mistakes"), "forgotten");
    // The notification slides in, offering Undo.
    page.wait(Duration::from_secs(1));
    page.click("undo-forget-mistakes");
    assert_eq!(page.script.count::<calls::RestoreRepertoireMisses>(), 1);
    assert!(page.enabled("forget-mistakes"), "brought back");

    // Restart line, and the board turned for Black: White's first move is played for you.
    page.click("restart-line");
    assert_eq!(page.feedback_title(), "New line");
    page.click(("repertoire-color", 1usize));
    page.wait(REPLY);
    page.drag_square("e7", "e5", false);
    assert_eq!(page.feedback_title(), "e5 ✓");
}

/// The Italian's line, due for review since long ago.
fn due_italian() -> Library {
    let mut library = italian();
    let chapter = library.studies[0].chapters[0].clone();
    let roots = kchess_domain::training::repertoire_lines::study_roots(&[chapter]);
    let leaves = kchess_domain::training::repertoire_lines::leaves(&roots[0]);
    let line = kchess_domain::training::repertoire_lines::line_id(&roots[0], &leaves[0]);
    let card = json!({ "interval": 1, "ease": 2.5, "due": 0, "reps": 1, "lapses": 0 });
    library.repertoire_schedule =
        serde_json::from_value(json!({ "s1:white": { line: card } })).expect("a schedule");
    library
}

/// A line due for review comes up first and the schedule says how many are due; once reviewed,
/// Review due lines says none is left.
#[gpui_kit::test]
fn a_due_line_is_reviewed_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), |script| {
        repertoire_core(script);
        script.answer::<calls::PracticeLibrary>(due_italian());
    });
    page.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::TrainStudy("s1".into()), window, cx);
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireChapter(Some("c1".into())),
        );
    });
    assert_eq!(page.label("repertoire-due").as_deref(), Some("1 line due"));
    assert_eq!(page.feedback_title(), "Line due for review");
    assert!(
        page.actions()
            .contains(&crate::Action::Repertoire(RepertoireAction::Review))
    );
    page.click("review-due");
    assert_eq!(page.feedback_title(), "Line due for review");
    for (from, to) in [("e2", "e4"), ("g1", "f3"), ("f1", "c4")] {
        page.drag_square(from, to, true);
        page.wait(Duration::from_millis(500));
    }
    let reviewed = page.script.calls::<calls::ReviewRepertoireLine>();
    assert_eq!(reviewed.len(), 1);
    assert_eq!(reviewed[0][2], true, "answered without a mistake");
    page.wait(REPLY);
    assert_eq!(page.feedback_title(), "Due lines reviewed");
    assert!(!page.enabled("review-due"));
}

/// An opening from the Openings page is drilled on its named line; without the explorer its
/// popular replies are left out. Save as study saves the line.
#[gpui_kit::test]
fn an_opening_is_drilled_and_saved_as_a_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Openings, |script| {
        repertoire_core(script);
        script
            .fail::<calls::PositionLookup>("Lichess is unreachable")
            .answer::<calls::StudyCommand>(StudyCommandResult {
                id: Some("s2".into()),
                conflict: None,
                removed: None,
                studies: italian().studies,
                order: None,
            });
    });
    page.in_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Sicilian Defense".into(),
            moves: vec!["e2e4".into(), "c7c5".into()],
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
    });
    let repertoire = page.read(|page| page.repertoire()).expect("the trainer");
    let drilled = page.read_with(|_, cx| repertoire.read(cx).drilled_opening().map(str::to_string));
    assert_eq!(drilled.as_deref(), Some("Sicilian Defense"));
    assert_eq!(
        page.script.count::<calls::PositionLookup>(),
        1,
        "stops at the failure"
    );
    page.drag_square("e2", "e4", true);
    assert_eq!(page.feedback_title(), "e4 ✓");
    page.wait(Duration::from_millis(500));
    assert_eq!(page.feedback_title(), "End of this line");

    page.click("save-opening");
    let saved = page.script.calls::<calls::StudyCommand>();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0][0]["name"], "Sicilian Defense");
    let studies = page.read_with(|_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .items()
            .len()
    });
    assert_eq!(studies, 1, "the study saved is listed");
}

fn played(
    uci: &str,
    san: &str,
    games: u64,
    verdict: Option<GameDbVerdict>,
) -> GameDbRepertoireMove {
    GameDbRepertoireMove {
        uci: uci.into(),
        san: san.into(),
        games,
        white: games / 2,
        draws: games / 4,
        black: games / 4,
        rating: None,
        verdict,
    }
}

/// Check: the repertoire's moves against the databases list the rare ones with the move most
/// played instead, which opens on the analysis board or joins the repertoire; against your games
/// and a player's, where the games left it.
#[gpui_kit::test]
fn a_repertoire_is_checked_against_databases_and_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), repertoire_core);
    let board = Board::default();
    let analysis = board.clone();
    page.in_window(move |window, cx| {
        cx.set_global(Analysis(Rc::new(analysis)));
        kchess_ui_nav::link::follow(Link::TrainStudy("s1".into()), window, cx);
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireChapter(Some("c1".into())),
        );
    });
    list(
        &mut page,
        vec![
            database("own", DatabaseSource::Own, None),
            database("masters", DatabaseSource::Master, None),
            database("hikaru", DatabaseSource::Player, Some("Hikaru")),
        ],
    );
    page.script
        .on::<calls::GameDbRepertoire>(|call| {
            Ok(call
                .steps
                .0
                .iter()
                .map(|step| GameDbRepertoireCheck {
                    fen: step.fen.clone(),
                    games: 100,
                    moves: vec![
                        played("d2d4", "d4", 80, None),
                        played(&step.moves[0], "e4", 2, Some(GameDbVerdict::Rare)),
                    ],
                })
                .collect())
        })
        .answer::<calls::GameDbRepertoireGames>(GameDbRepertoireGames {
            games: 7,
            reached: 5,
            gaps: vec![GameDbRepertoireGap {
                step: 0,
                uci: "d2d4".into(),
                san: "d4".into(),
                yours: true,
                prepared: false,
                games: 2,
                won: 1,
                drawn: 1,
                lost: 0,
                last: Some("2024.05.01".into()),
            }],
        })
        .answer::<calls::GameDbRepertoirePlayer>(GameDbRepertoireGames {
            games: 0,
            reached: 0,
            gaps: Vec::new(),
        });

    page.click("repertoire-check");
    page.click_label("Against databases");
    let summary = page.label("repertoire-check-summary").expect("checked");
    assert_eq!(summary, "3 moves checked · 3 to look at");
    page.click(("repertoire-check-move", 0usize));
    assert_eq!(
        board.0.borrow().last().map(String::as_str),
        Some("line e2e4")
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against databases");
    page.click(("repertoire-check-add", 0usize));
    assert_eq!(
        board.0.borrow().last().map(String::as_str),
        Some("study s1 c1 d2d4")
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against your games");
    assert_eq!(
        page.label("repertoire-games-summary").as_deref(),
        Some("7 games as White · 5 in the repertoire · 2 left it")
    );
    page.click(("repertoire-games-move", 0usize));
    assert_eq!(
        board.0.borrow().last().map(String::as_str),
        Some("line d2d4")
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against Hikaru");
    assert_eq!(
        page.label("repertoire-games-summary").as_deref(),
        Some("None of Hikaru's games as Black")
    );
    let asked = page.script.calls::<calls::GameDbRepertoirePlayer>();
    assert_eq!(asked[0][2], "hikaru");
}
