//! Practice, offline: the board-vision drills and the trainers that need no account.

use super::Harness;
use crate::game::puzzle::PuzzleStatus;
use crate::pages::Page;

fn practice(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Practice");
    app
}

/// Open a tab of the page.
pub(super) fn tab(app: &mut Harness, tab: crate::pages::practice::Tab) {
    app.click(super::tab("practice-tabs", tab));
    assert_eq!(
        app.find(super::tab("practice-tabs", tab)).selected(),
        Some(true)
    );
}

/// Wait until the element's accessible label is `label`.
fn wait_for_label(app: &mut Harness, id: &'static str, label: &str) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("{id} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Scroll `list` until `id` is in view.
pub(super) fn reveal(app: &mut Harness, list: &'static str, id: &'static str) {
    use gpui_kit::test::TestWindowExt as _;
    for _ in 0..30 {
        if app.shows(id) {
            return;
        }
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-300.));
            window.scroll(list, gpui_kit::ScrollDelta::Pixels(by), cx);
        });
    }
    app.find(id);
}

/// Whether a square is light, as a name like "e4" says it.
fn is_light(square: &str) -> bool {
    let bytes = square.as_bytes();
    (bytes[0] - b'a' + bytes[1] - b'1') % 2 == 1
}

#[gpui_kit::test]
fn every_trainer_opens_without_an_account(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    assert_eq!(
        app.find(super::tab(
            "practice-tabs",
            crate::pages::practice::Tab::Coordinates
        ))
        .selected(),
        Some(true)
    );
    app.find("coordinates-start");
    tab(&mut app, crate::pages::practice::Tab::Colors);
    app.find("square-colors-start");
    tab(&mut app, crate::pages::practice::Tab::Knight);
    app.find("knight-start");
    tab(&mut app, crate::pages::practice::Tab::Visualise);
    app.find("visualise-start");
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.find("card-checkmate-patterns-1");
    tab(&mut app, crate::pages::practice::Tab::Openings);
    app.find("open-studies");
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
}

#[gpui_kit::test]
fn a_coordinates_run_scores_the_clicked_square(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.click("coordinates-start");
    let target = app.find("coordinates-target").label().unwrap().to_string();
    assert_eq!(target.len(), 2, "a square is asked for: {target:?}");
    assert_eq!(app.find("run-score").label(), Some("0"));

    // A wrong square scores nothing.
    let wrong = if target == "a1" { "h8" } else { "a1" };
    app.click_square(wrong, true);
    assert_eq!(app.find("run-score").label(), Some("0"));

    let target = app.find("coordinates-target").label().unwrap().to_string();
    app.click_square(&target, true);
    wait_for_label(&mut app, "run-score", "1");

    app.click("coordinates-end");
    assert_eq!(app.status(), "1 correct · 50% accuracy");
    assert!(app.enabled("coordinates-start"));
}

/// Regression: every answer kept its flash's timer until the next run, so an untimed run grew by
/// one with each square clicked. The drill now keeps its clock and the last answer's flash.
#[gpui_kit::test]
fn a_coordinates_run_keeps_one_flash_timer(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.click("coordinates-start");
    for _ in 0..10 {
        let target = app.find("coordinates-target").label().unwrap().to_string();
        let wrong = if target == "a1" { "h8" } else { "a1" };
        app.click_square(wrong, true);
    }
    let timers = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).coordinates())
            .expect("the coordinates drill")
            .read(cx)
            .timer_count()
    });
    assert_eq!(timers, 2, "the clock and the last flash");
}

/// The Coordinates drill on screen.
fn coordinates(
    app: &mut Harness,
) -> gpui_kit::Entity<crate::pages::practice::coordinates::Coordinates> {
    app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).coordinates())
            .expect("the coordinates drill")
    })
}

/// The square Name the square asks for, ringed on the board.
fn asked(app: &mut Harness) -> String {
    let drill = coordinates(app);
    app.cx
        .update(|cx| drill.read(cx).target_for_test().to_string())
}

/// Regression: a key typed in Name the square's box reached the page's keys too, so each square
/// was answered twice, the second time against the next square asked.
#[gpui_kit::test]
fn a_square_typed_in_the_box_answers_once(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.click(("coordinates-mode", 1usize));
    app.click("coordinates-start");
    app.click_label("Type the square");
    let target = asked(&mut app);
    for key in target.chars() {
        app.press(&key.to_string());
    }
    wait_for_label(&mut app, "run-score", "1");
    app.click("coordinates-end");
    assert_eq!(app.status(), "1 correct · 100% accuracy");
}

/// Name the square takes a square said aloud, and a voice run keeps its own best.
#[gpui_kit::test]
fn a_spoken_square_answers_in_name_the_square(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.click(("coordinates-mode", 1usize));
    app.find(("coordinates-voice", 0usize));
    app.click("coordinates-start");
    let target = asked(&mut app);
    let spoken = format!("{} {}", &target[..1], &target[1..]);
    let drill = coordinates(&mut app);
    app.cx
        .update(|cx| drill.update(cx, |drill, cx| drill.hear_for_test(&spoken, cx)));
    wait_for_label(&mut app, "run-score", "1");
    // Find the square has no Voice to answer with.
    app.click("coordinates-end");
    app.click(("coordinates-mode", 0usize));
    assert!(!app.shows(("coordinates-voice", 0usize)));
}

/// Knight paths takes the square to jump to typed in the box under the board, as a click
/// would, and refuses one that is no knight jump.
#[gpui_kit::test]
fn a_typed_square_jumps_the_knight(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Knight);
    app.click("knight-start");
    let drill = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).knight())
            .expect("the knight drill")
    });
    let (from, goal) = app.cx.update(|cx| {
        let drill = drill.read(cx);
        (
            drill.knight_for_test().to_string(),
            drill.goal_for_test().to_string(),
        )
    });
    let square: shakmaty::Square = from.parse().expect("a square");
    let jumps: Vec<String> = shakmaty::attacks::knight_attacks(square)
        .into_iter()
        .map(|square| square.to_string())
        .collect();
    let to = jumps
        .iter()
        .find(|to| **to != goal)
        .expect("a jump")
        .clone();
    // A square two files over and on the same rank is never a knight jump.
    let file = (square.file() as i32 + if (square.file() as i32) < 4 { 2 } else { -2 }) as u32;
    let refused = shakmaty::Square::from_coords(shakmaty::File::new(file), square.rank());
    app.click_label("Type the square");
    for key in refused.to_string().chars() {
        app.press(&key.to_string());
    }
    let knight = |app: &mut Harness| {
        app.cx
            .update(|cx| drill.read(cx).knight_for_test().to_string())
    };
    assert_eq!(knight(&mut app), from);
    for key in to.chars() {
        app.press(&key.to_string());
    }
    assert_eq!(knight(&mut app), to);
}

/// Regression: the side panel's choices wrapped, so Untimed took a second row of Length on its
/// own and the modes stacked; and its switches sat before their labels where Settings puts them
/// after. At every window size each choice keeps one row inside the panel, and each switch ends its
/// row, after its label.
#[gpui_kit::test]
fn the_coordinates_panel_keeps_each_choice_on_one_row(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{ElementId, px, size};
    // In a short window the panel scrolls, or sits under the board: where things are laid out is
    // read whether or not they show.
    fn bounds(app: &mut Harness, id: impl Into<ElementId>) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        let id = id.into();
        app.with_window(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window
                .try_find(id.clone())
                .unwrap_or_else(|| panic!("{id:?} is drawn"))
                .bounds()
        })
    }
    let mut app = practice(cx);
    app.find("coordinates-start");
    for (width, height) in super::SIZES {
        app.cx
            .simulate_window_resize(app.window, size(px(width), px(height)));
        app.settle();
        let panel = bounds(&mut app, "coordinates-panel");
        for (bar, count) in [
            ("coordinates-mode", 2usize),
            ("coordinates-length", 5),
            ("coordinates-side", 3),
        ] {
            let first = bounds(&mut app, (bar, 0usize));
            for index in 0..count {
                let pill = bounds(&mut app, (bar, index));
                assert_eq!(
                    pill.origin.y, first.origin.y,
                    "{bar}'s choice {index} shares the first one's row at {width}×{height}"
                );
                assert!(
                    pill.right() <= panel.right(),
                    "{bar}'s choice {index} stays inside the panel at {width}×{height}"
                );
            }
        }
        for id in [
            "coordinates-limited",
            "coordinates-show",
            "coordinates-pieces",
        ] {
            let label = bounds(&mut app, format!("{id}-label"));
            assert!(
                bounds(&mut app, id).left() > label.right(),
                "{id}'s switch follows its label at {width}×{height}"
            );
        }
    }
}

#[gpui_kit::test]
fn a_coordinates_run_can_be_limited_to_some_files_and_ranks(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.click("coordinates-limited");
    assert_eq!(app.find("coordinates-limited").checked(), Some(true));
    for file in "bcdefgh".chars() {
        app.click(format!("kchess:coordinates-files-{file}"));
    }
    for rank in "2345678".chars() {
        app.click(format!("kchess:coordinates-ranks-{rank}"));
    }
    app.click("coordinates-start");
    // Only a1 is left, so every question is a1.
    assert_eq!(app.find("coordinates-target").label(), Some("a1"));
    app.click_square("a1", true);
    wait_for_label(&mut app, "run-score", "1");
    assert_eq!(app.find("coordinates-target").label(), Some("a1"));
    app.click("coordinates-end");
    assert_eq!(app.status(), "1 correct · 100% accuracy");
}

#[gpui_kit::test]
fn the_square_colour_drill_scores_keys_and_buttons(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Colors);
    app.click("square-colors-start");
    assert_eq!(app.find("square-score").label(), Some("0 correct"));

    // The right key counts.
    let square = app.find("square-prompt").label().unwrap().to_string();
    app.press(if is_light(&square) { "l" } else { "d" });
    wait_for_label(&mut app, "square-score", "1 correct");

    // The wrong button does not.
    let square = app.find("square-prompt").label().unwrap().to_string();
    app.click(if is_light(&square) {
        "answer-dark"
    } else {
        "answer-light"
    });
    assert_eq!(app.find("square-score").label(), Some("1 correct"));

    // The right button does.
    let square = app.find("square-prompt").label().unwrap().to_string();
    app.click(if is_light(&square) {
        "answer-light"
    } else {
        "answer-dark"
    });
    wait_for_label(&mut app, "square-score", "2 correct");
}

/// Regression: each answer's flash timer was kept until the next run, as in Coordinates.
#[gpui_kit::test]
fn a_square_colour_run_keeps_one_flash_timer(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Colors);
    app.click("square-colors-start");
    for _ in 0..10 {
        app.click("answer-light");
    }
    let timers = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).colors())
            .expect("the square colours drill")
            .read(cx)
            .timer_count()
    });
    assert_eq!(timers, 2, "the clock and the last flash");
}

#[gpui_kit::test]
fn a_knight_run_asks_for_a_path_and_a_skip_shows_the_shortest(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Knight);
    app.click("knight-start");
    let target = app.find("knight-target").label().unwrap().to_string();
    assert!(target.starts_with("Reach "), "{target:?}");
    app.click("knight-skip");
    let notice = app.find("knight-notice").label().unwrap().to_string();
    assert!(
        notice.starts_with("Skipped — the shortest path was"),
        "{notice:?}"
    );
    app.click("knight-end");
    assert_eq!(app.status(), "0 shortest paths · 0 reached");
    assert!(app.enabled("knight-start"));
}

/// The Visualise drill on screen.
fn visualise(app: &mut Harness) -> gpui_kit::Entity<crate::pages::practice::visualise::Visualise> {
    app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).visualise())
            .expect("the visualise drill")
    })
}

/// Answer the Visualise round on screen, rightly or not: a choice by its number key when right
/// and by its button when wrong, or a square clicked on the board.
fn answer_visualise(app: &mut Harness, right: bool) {
    use crate::pages::practice::visualise::Expected;
    let drill = visualise(app);
    let expected = app
        .cx
        .update(|cx| drill.read(cx).expected_for_test())
        .expect("a round");
    match expected {
        Expected::Choice {
            right: index,
            count,
        } if right => {
            app.press(&(index + 1).to_string());
            assert!(count >= 2, "{count} choices");
        }
        Expected::Choice {
            right: index,
            count,
        } => {
            app.click(("visualise-choice", (index + 1) % count));
        }
        Expected::Square(square) if right => app.click_square(&square, true),
        Expected::Square(square) => {
            app.click_square(if square == "a1" { "h8" } else { "a1" }, true)
        }
    }
}

/// Visualise reads the moves without playing them, scores a round answered right and not one
/// answered wrong, plays the moves out, and goes on to the next round by itself.
#[gpui_kit::test]
fn a_visualise_run_scores_the_rounds_answered_right(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Visualise);
    app.click("visualise-start");
    let moves = app.find("visualise-moves").label().unwrap().to_string();
    assert!(moves.starts_with(|c: char| c.is_ascii_digit()), "{moves:?}");
    let question = app.find("visualise-question").label().unwrap().to_string();
    assert!(question.ends_with('?'), "{question:?}");
    assert_eq!(app.find("run-score").label(), Some("0"));

    answer_visualise(&mut app, true);
    wait_for_label(&mut app, "run-score", "1");
    assert_eq!(app.status(), "Correct");
    let drill = visualise(&mut app);
    let asked = app.cx.update(|cx| drill.read(cx).asked_for_test());
    app.click("visualise-next");
    assert_eq!(
        app.cx.update(|cx| drill.read(cx).asked_for_test()),
        asked + 1
    );

    answer_visualise(&mut app, false);
    assert_eq!(app.status(), "Wrong");
    assert_eq!(app.find("run-score").label(), Some("1"));
    // The moves play out on the board, then the next round starts.
    app.wait_for("the next round", |_, cx| {
        drill.read(cx).asked_for_test() == asked + 2
    });

    app.click("visualise-end");
    assert_eq!(app.status(), "1 correct · 50% accuracy");
    assert!(app.enabled("visualise-start"));
}

#[gpui_kit::test]
fn endgame_drills_open_and_return_to_the_courses(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-drills");
    app.click("card-drills");
    app.find("chess-board");
    app.find("drill-hint");
    assert!(!app.shows("card-drills"));
    app.click("drills-back");
    app.find("endgame-courses");
    assert!(!app.shows("chess-board"));
}

/// Practice → Endgames → Missed endgames: a drill you missed is due again at once and listed
/// alone, one you only solved is not; solved once it came back, it waits for tomorrow and the
/// card goes.
#[gpui_kit::test]
fn missed_endgame_drills_come_back(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    let save = |app: &mut Harness, drill: &str, success: bool| {
        let detail = serde_json::json!({ "moves": 3, "success": success });
        app.request(kchess_contracts::calls::SaveRun {
            run: kchess_contracts::types::RunInput {
                kind: kchess_contracts::types::RunKind::Endgame,
                variant: drill.to_string(),
                score: if success { 1. } else { 0. },
                detail: detail.as_object().cloned().unwrap_or_default(),
            },
        });
    };
    save(&mut app, "kq-vs-k", true);
    save(&mut app, "kr-vs-k", false);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-due");
    assert_eq!(app.find("card-due").label(), Some("Missed endgames"));
    app.click("card-due");
    app.find("drill-hint");
    let drill = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_drills(cx))
            .expect("the drills")
            .read(cx)
            .drill()
            .clone()
    });
    assert_eq!(drill.id, "kr-vs-k");
    app.find("training-kr-vs-k");
    assert!(!app.shows("training-kq-vs-k"), "solved, never missed");
    save(&mut app, "kr-vs-k", true);
    app.click("drills-back");
    reveal(&mut app, "endgame-courses", "card-drills");
    app.wait_for("the missed drill to wait for tomorrow", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("card-due").is_none()
    });
}

/// Endgames reads the missed drills again on each way back to the courses; a read from before
/// the drill was solved again, answered last, brought back its Missed endgames card.
#[gpui_kit::test]
fn an_earlier_schedule_read_does_not_bring_back_a_solved_drill(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = practice(cx);
    let save = |app: &mut Harness, success: bool| {
        let detail = serde_json::json!({ "moves": 3, "success": success });
        app.request(kchess_contracts::calls::SaveRun {
            run: kchess_contracts::types::RunInput {
                kind: kchess_contracts::types::RunKind::Endgame,
                variant: "kr-vs-k".to_string(),
                score: if success { 1. } else { 0. },
                detail: detail.as_object().cloned().unwrap_or_default(),
            },
        });
    };
    save(&mut app, false);
    let early = app.hold_answers::<kchess_contracts::calls::RunSchedule>();
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-drills");
    early.stop_holding();
    save(&mut app, true);
    app.click("card-drills");
    app.click("drills-back");
    reveal(&mut app, "endgame-courses", "card-drills");
    app.wait_for("the courses", |window, _| {
        window.try_find("card-drills").is_some()
    });
    early.release();
    app.holds_for_a_while("no missed drill", |window, _| {
        window.try_find("card-due").is_none()
    });
}

/// Home → Today's practice: a repertoire line answered wrong and an endgame drill missed are
/// listed, and nothing for mistakes with none saved; each opens its practice on what is due.
#[gpui_kit::test]
fn home_lists_todays_practice_and_opens_it(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::check::{RepertoireKey, RepertoireLine};
    let mut app = Harness::start(cx);
    let made = std::rc::Rc::new(std::cell::RefCell::new(None));
    app.cx.update(|cx| {
        let save = cx
            .global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .command(kchess_contracts::types::StudyCommand::Save {
                name: "Open games".into(),
                pgn: "1. e4 e5 2. Nf3 (2. Bc4) *".into(),
                id: None,
                chapter_id: None,
            });
        let made = made.clone();
        cx.spawn(async move |_| {
            *made.borrow_mut() = save.await.expect("the study is saved").id;
        })
        .detach();
    });
    app.wait_for("the study", |_, _| made.borrow().is_some());
    let study = made.borrow().clone().expect("its id");
    app.request(kchess_contracts::calls::ReviewRepertoireLine {
        key: RepertoireKey(format!("{study}:white")),
        line: RepertoireLine("e2e4 e7e5 g1f3".into()),
        correct: false,
    });
    app.request(kchess_contracts::calls::SaveRun {
        run: kchess_contracts::types::RunInput {
            kind: kchess_contracts::types::RunKind::Endgame,
            variant: "kr-vs-k".into(),
            score: 0.,
            detail: serde_json::Map::new(),
        },
    });
    // Home reads what is due each time it is shown.
    app.open("Practice");
    app.open("Home");
    app.wait_for("today's practice", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("home-due-endgames").is_some()
    });
    assert_eq!(
        app.find(("home-due-repertoire", 0usize)).label(),
        Some("Open games · White: 1 line")
    );
    assert_eq!(
        app.find("home-due-endgames").label(),
        Some("Missed endgames: 1 endgame")
    );
    assert!(!app.shows("home-due-mistakes"));
    app.click("home-due-endgames");
    app.find("drill-hint");
    let drill = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_drills(cx))
            .expect("the drills")
            .read(cx)
            .drill()
            .id
            .clone()
    });
    assert_eq!(drill, "kr-vs-k");
    app.open("Home");
    app.click(("home-due-repertoire", 0usize));
    app.wait_for("the due line", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .any(|element| element.label() == Some("Line due for review"))
    });
    let chosen = app.cx.update(|cx| {
        crate::prefs::get(cx)
            .repertoire_study
            .clone()
            .unwrap_or_default()
    });
    assert_eq!(chosen, study);
}

/// The fixture tablebases (KQ vs K and KR vs K) in `profile`, where the core finds them.
pub(super) fn with_tablebases(profile: &std::path::Path) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/kchess-core-store/src/tablebase/fixtures");
    let folder = profile.join("tablebases");
    std::fs::create_dir_all(&folder).expect("the folder");
    for name in ["KQvK.rtbw", "KQvK.rtbz", "KRvK.rtbw", "KRvK.rtbz"] {
        std::fs::copy(fixtures.join(name), folder.join(name)).expect("a table");
    }
}

/// Insights → Won endgames: the synced games that reached a won KR vs K, one won and one drawn
/// after a rook left to be taken, are its line, which opens that position in Your endgames.
#[gpui_kit::test]
fn an_insights_endgame_opens_the_positions_it_let_go(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::set_up;
    use crate::pages::insights::InsightsPage;
    let fen = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    let mut app = Harness::start_with(cx, with_tablebases);
    let _lichess = app.connect_with("Endgamer", false, |session| {
        session.synced = vec![
            set_up("Kept0001", "Endgamer", true, fen, "Ra8 Kc2", Some("white")),
            set_up("Slip0001", "Endgamer", true, fen, "Ra2+ Kxa2", None),
        ];
    });
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Insights");
    app.wait_for("the synced games' report", |_, cx| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.settled() && page.report_total() == Some(2.)
        })
    });
    let line = app.find(("insights-endgame-won", 0usize));
    assert_eq!(line.label(), Some("KR vs K: 1 let go"));
    // Below the headline and the breakdown cards, the line starts under the window's edge:
    // scrolled to, as a player would.
    let middle = app.with_window(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height / 2.)
    });
    app.scroll_point(middle, gpui_kit::px(-400.));
    app.click(("insights-endgame-won", 0usize));
    app.find("drill-hint");
    let drill = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_drills(cx))
            .expect("the drills")
            .read(cx)
            .drill()
            .clone()
    });
    assert_eq!((drill.fen.as_str(), drill.goal.as_str()), (fen, "win"));
    assert_eq!(
        drill.idea,
        "Against Bob you played 1. Ra2+ here, which only draws."
    );
}

/// Insights → Tactics you miss: a synced game Lichess analysed, where your 1. a3 was a blunder
/// that let Nc7+ go, counts one missed fork; its line opens Your mistakes on that position alone,
/// with the fork to find.
#[gpui_kit::test]
fn an_insights_tactic_opens_its_positions_in_your_mistakes(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::set_up;
    use crate::pages::insights::InsightsPage;
    use kchess_contracts::types::MissedTactic;
    let fen = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1";
    let mut app = Harness::start(cx);
    let _lichess = app.connect_with("Tactician", false, |session| {
        let mut game = set_up("Fork0001", "Tactician", true, fen, "a3 h6", Some("black"));
        game["analysis"] = serde_json::json!([
            { "eval": 0, "best": "b5c7", "variation": "Nc7+ Kd7 Nxa8",
              "judgment": { "name": "Blunder", "comment": "Nc7+ was best." } },
            { "eval": 0 },
        ]);
        session.synced = vec![game];
    });
    app.open("Insights");
    app.wait_for("the reviewed game's tactics", |_, cx| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.settled() && page.report().is_some_and(|report| report.tactics.is_some())
        })
    });
    let line = app.find(("insights-tactic", 0usize));
    assert_eq!(line.label(), Some("Forks missed: once"));
    let middle = app.with_window(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height / 2.)
    });
    app.scroll_point(middle, gpui_kit::px(-400.));
    app.click(("insights-tactic", 0usize));
    app.wait_for("the missed fork on the board", |_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .is_some_and(|mistakes| mistakes.read(cx).current().is_some())
    });
    let (tactic, drill) = app.with_window(|_, cx| {
        let mistakes = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("Your mistakes");
        let mistakes = mistakes.read(cx);
        (
            mistakes.tactic(),
            mistakes.current().cloned().expect("a drill"),
        )
    });
    assert_eq!(tactic, Some(MissedTactic::MissedFork));
    assert_eq!(drill.tactic, Some(MissedTactic::MissedFork));
    assert_eq!(
        (drill.fen.as_str(), drill.solution[0].as_str()),
        (fen, "b5c7")
    );
}

/// Practice → Endgames → Your endgames: with the tablebases on disk, the KR vs K your game drew
/// by leaving the rook to be taken is a drill from the position before that move, with White,
/// to win; the game that kept the rook safe is not one.
#[gpui_kit::test]
fn your_endgames_replay_what_your_games_let_slip(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start_with(cx, with_tablebases);
    let fen = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    for (id, moves) in [("slip", &["a1a2", "b2a2"][..]), ("safe", &["a1a8"][..])] {
        let game = serde_json::json!({
            "id": id, "source": "computer", "startedAt": 1_761_091_200_000_i64,
            "updatedAt": 1_761_091_260_000_i64, "white": "You", "black": "Stockfish",
            "result": "1/2-1/2", "reason": "Insufficient material", "timeControl": "-",
            "finished": true, "setup": { "variant": "standard", "fen": fen }, "moves": moves,
        });
        app.request(kchess_contracts::calls::SaveArchivedGame {
            game: kchess_contracts::check::ArchivedGame(game),
        });
    }
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-yours");
    assert_eq!(app.find("card-yours").label(), Some("Your endgames"));
    app.click("card-yours");
    app.find("drill-hint");
    let drill = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_drills(cx))
            .expect("the drills")
            .read(cx)
            .drill()
            .clone()
    });
    assert_eq!(
        (
            drill.title.as_str(),
            drill.fen.as_str(),
            drill.player.as_str(),
            drill.goal.as_str()
        ),
        ("KR vs K", fen, "white", "win")
    );
    assert_eq!(
        drill.idea,
        "Against Stockfish you played 1. Ra2+ here, which only draws."
    );
    // Only the game that let it slip.
    assert_eq!(
        app.find(format!("training-{}", drill.id)).label(),
        Some("KR vs K")
    );
    app.click("drills-back");
    app.find("endgame-courses");
}

/// Your endgames without the tablebases: the card says they are needed, and its page opens
/// Settings → Storage, where they download.
#[gpui_kit::test]
fn your_endgames_lead_to_the_tablebases(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let game = serde_json::json!({
        "id": "a", "source": "computer", "startedAt": 1_761_091_200_000_i64,
        "updatedAt": 1_761_091_260_000_i64, "white": "You", "black": "Stockfish",
        "result": "1-0", "reason": "Checkmate", "timeControl": "-", "finished": true,
        "setup": { "variant": "standard", "fen": crate::game::STANDARD_FEN },
        "moves": ["e2e4"],
    });
    app.request(kchess_contracts::calls::SaveArchivedGame {
        game: kchess_contracts::check::ArchivedGame(game),
    });
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-yours");
    app.click("card-yours");
    app.click("your-endgames-tablebases");
    app.wait_for_page(Page::Settings);
    app.find("storage-tablebases");
}

/// A drill's move box dropped a move it could not play without a word; it says so now.
#[gpui_kit::test]
fn an_endgame_drill_refuses_a_typed_move_with_a_word(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-drills");
    app.click("card-drills");
    app.find("drill-hint");
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("zz9");
    app.press("enter");
    assert_eq!(
        app.find("move-box-message").label(),
        Some("Enter a legal move, such as Nf3 or g1f3")
    );
}

/// F turns an endgame drill's board, as its button does.
#[gpui_kit::test]
fn f_flips_an_endgame_drill(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-drills");
    app.click("card-drills");
    app.find("drill-hint");
    assert!(app.white_at_bottom());
    app.click("chess-board");
    app.press("f");
    assert!(!app.white_at_bottom());
}

/// An endgame drill's buttons are in Quick Pick, those it allows now.
#[gpui_kit::test]
fn an_endgame_drill_is_flipped_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-drills");
    app.click("card-drills");
    app.find("drill-hint");
    app.press("secondary-k");
    app.type_text(">");
    // Zen mode leads, as on every page it applies to.
    super::palette::wait_for_first(&mut app, "Zen mode");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..7usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    // Nothing was played, so there is nothing to take back.
    assert_eq!(&listed[1..4], ["Hint", "Flip board", "Restart"]);
    app.type_text("Flip board");
    super::palette::wait_for_first(&mut app, "Flip board");
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    assert!(!app.white_at_bottom());
}

#[gpui_kit::test]
fn a_checkmate_lesson_takes_back_a_wrong_move_and_accepts_the_mate(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.click("card-checkmate-patterns-2");
    app.click("training-cp2-balestra");
    // Found by its name, as a screen reader finds it: the button's text is drawn as a child.
    app.click_label("Next");
    assert_eq!(app.status(), "Your turn");
    app.drag_square("d3", "c4", true);
    wait_for_label(&mut app, "status-banner", "Not the move — try again");
    // The refused bishop is back on d3 to make the mate.
    app.drag_square("d3", "b5", true);
    wait_for_label(&mut app, "status-banner", "Checkmate");
    app.click("lesson-back");
    app.find("card-checkmate-patterns-2");
}

/// A lesson's buttons are in Quick Pick: its steps are gone through from there.
#[gpui_kit::test]
fn a_lesson_is_stepped_through_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.click("card-checkmate-patterns-2");
    app.click("training-cp2-balestra");
    app.find("lesson-next");
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
        super::palette::wait_until_closed(app);
    };
    run(&mut app, "Next");
    assert_eq!(app.status(), "Your turn");
    run(&mut app, "Previous step");
    app.wait_gone("lesson-previous");
    run(&mut app, "All courses");
    app.find("card-checkmate-patterns-2");
}

#[gpui_kit::test]
fn an_empty_repertoire_and_empty_mistakes_lead_elsewhere(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Openings);
    assert!(app.enabled("browse-openings"));
    app.click("open-studies");
    app.wait_for_page(Page::Studies);

    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    assert!(!app.shows("practice-due"));
    app.click("review-a-game");
    app.wait_for_page(Page::History);
}

/// A mistake from a Crazyhouse game is drilled by Crazyhouse's rules: the pockets are beside the
/// board, and the answer is a drop.
#[gpui_kit::test]
fn a_crazyhouse_mistake_is_solved_with_a_drop(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "zh-drop",
                    "fen": "rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 2 4",
                    "solution": ["P@d4"],
                    "variant": "crazyhouse",
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    app.click("practice-due");
    app.click("pocket-White-Pawn");
    app.click_square("d4", true);
    app.wait_for("the drop to solve the drill", |_, cx| {
        mistakes.read(cx).board().read(cx).status() == PuzzleStatus::Solved
    });
}

/// Your mistakes opens at its overview each time its tab is chosen, wherever it was left: the
/// page follows the tab as it is chosen, not as it is drawn.
#[gpui_kit::test]
fn your_mistakes_opens_at_its_overview_again(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "left-mid-drill",
                    "fen": "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
                    "solution": ["g1f3"],
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    // The drill takes the overview's place.
    app.click("practice-due");
    app.wait_gone("practice-early");
    tab(&mut app, crate::pages::practice::Tab::Coordinates);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    // The overview, read again: the profile saved no mistake.
    app.find("review-a-game");
}

/// A saved mistake is practised from Quick Pick, as the trainer's buttons do.
#[gpui_kit::test]
fn a_mistake_is_practised_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    app.cx.update(|cx| {
        let mistakes = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer");
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "back-rank",
                    "fen": "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1",
                    "solution": ["a1a8"],
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
        super::palette::wait_until_closed(app);
    };
    run(&mut app, "Practice due positions");
    app.find("mistake-solution");
    app.press("secondary-k");
    app.type_text(">");
    super::palette::wait_for_first(&mut app, "Hint: piece to move");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..6usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    // Flip board too, whose F every board answers through the keymap.
    assert_eq!(
        &listed[..5],
        [
            "Hint: piece to move",
            "Show solution",
            "Flip board",
            "Next due position",
            "Review early"
        ]
    );
}

/// 2026-12-02: Quick Pick made its results once for each query and kept them, watching the page
/// but not the views inside it, so the Mistakes trainer's commands stayed as they were while it
/// was open: none, after a mistake came in. The page's commands are read as they are shown.
#[gpui_kit::test]
fn quick_pick_follows_the_mistakes_trainer_while_open(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    app.press("secondary-k");
    app.type_text(">practice due");
    let offered = |window: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("palette-item", 0usize))
            .is_some_and(|item| item.label() == Some("Practice due positions"))
    };
    app.holds_for_a_while("nothing to practise", |window, cx| !offered(window, cx));
    app.cx.update(|cx| {
        let mistakes = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer");
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "back-rank",
                    "fen": "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1",
                    "solution": ["a1a8"],
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    // Within a second of the test's clock: the trainer is drawn inside the page, which is not
    // told, so before, the results stayed as they were until something else made them again.
    let mut ticks = 0;
    while !app.with_window(offered) {
        ticks += 1;
        assert!(ticks <= 20, "the due mistake is offered within a second");
        app.cx
            .executor()
            .advance_clock(std::time::Duration::from_millis(50));
    }
}

/// A solved mistake's board answers the keys as a puzzle's: the arrows step back through its
/// moves, and F turns it. A click on the board gives the keys back to the page.
#[gpui_kit::test]
fn a_solved_mistake_is_stepped_through_and_turned(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "mate",
                    "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                    "solution": ["h5f7"],
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    app.click("practice-due");
    app.click_square("h5", true);
    app.click_square("f7", true);
    app.wait_for("the mate to solve the drill", |_, cx| {
        mistakes.read(cx).board().read(cx).status() == PuzzleStatus::Solved
    });
    app.click("chess-board");
    app.press("left");
    assert_eq!(
        app.cx
            .update(|cx| mistakes.read(cx).board().read(cx).viewing()),
        Some(0)
    );
    app.press("f");
    assert!(!app.white_at_bottom());
}

/// Once a mistake is solved, Return goes on to the next due one, as on Puzzles.
#[gpui_kit::test]
fn return_goes_on_to_the_next_due_mistake(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    let mate = |id: &str| {
        serde_json::json!({
            "id": id,
            "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            "solution": ["h5f7"],
            "dueAt": 0,
        })
    };
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(vec![mate("first"), mate("second")], cx)
        })
    });
    app.click("practice-due");
    app.click("chess-board");
    // Not while it is being solved.
    app.press("enter");
    assert_eq!(
        app.cx
            .update(|cx| mistakes.read(cx).board().read(cx).status()),
        PuzzleStatus::Playing
    );
    app.click_square("h5", true);
    app.click_square("f7", true);
    app.wait_for("the mate to solve the drill", |_, cx| {
        mistakes.read(cx).board().read(cx).status() == PuzzleStatus::Solved
    });
    // The answer is saved in the core, whose drills (none: these were seeded here) come back;
    // seed the other one again once they have.
    app.wait_for("the answer to be saved", |_, cx| {
        !mistakes
            .read(cx)
            .actions()
            .contains(&crate::pages::practice::mistakes::MistakeAction::Next)
    });
    app.cx
        .update(|cx| mistakes.update(cx, |mistakes, cx| mistakes.seed(vec![mate("second")], cx)));
    app.click("chess-board");
    app.press("enter");
    app.wait_for("the next mistake", |_, cx| {
        mistakes.read(cx).board().read(cx).status() == PuzzleStatus::Playing
    });
}

/// Once a mistake is solved, “next” said goes on to the next due one, as Return does: voice no
/// longer goes quiet on the solved drill.
#[gpui_kit::test]
fn next_said_goes_on_to_the_next_due_mistake(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    let mate = |id: &str| {
        serde_json::json!({
            "id": id,
            "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            "solution": ["h5f7"],
            "dueAt": 0,
        })
    };
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(vec![mate("first"), mate("second")], cx)
        })
    });
    app.click("practice-due");
    let board = app.cx.update(|cx| mistakes.read(cx).board().clone());
    app.click_square("h5", true);
    app.click_square("f7", true);
    app.wait_for("the mate to solve the drill", |_, cx| {
        board.read(cx).status() == PuzzleStatus::Solved
    });
    app.wait_for("the answer to be saved", |_, cx| {
        !mistakes
            .read(cx)
            .actions()
            .contains(&crate::pages::practice::mistakes::MistakeAction::Next)
    });
    // With nothing due, “next” leaves the solved drill.
    app.cx
        .update(|cx| board.update(cx, |board, cx| board.hear("next", cx)));
    app.cx.run_until_parked();
    assert_eq!(
        app.cx.update(|cx| board.read(cx).status()),
        PuzzleStatus::Solved
    );
    assert!(app.cx.update(|cx| board.read(cx).voice_listening()));
    app.cx
        .update(|cx| mistakes.update(cx, |mistakes, cx| mistakes.seed(vec![mate("second")], cx)));
    app.cx
        .update(|cx| board.update(cx, |board, cx| board.hear("next", cx)));
    app.wait_for("the next mistake", |_, cx| {
        board.read(cx).status() == PuzzleStatus::Playing
    });
}

/// An Endgames lesson is gone through by voice: a spoken mate is played as a typed one, and
/// “next”, “retry” and “back” do what Next, Retry and the previous step's button do.
#[gpui_kit::test]
fn a_lesson_is_gone_through_by_voice(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.click("card-checkmate-patterns-2");
    app.click("training-cp2-balestra");
    app.find("lesson-next");
    let lesson = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_lesson(cx))
            .expect("the lesson")
    });
    let say = |app: &mut Harness, text: &str| {
        app.cx
            .update(|cx| lesson.update(cx, |lesson, cx| lesson.hear(text, cx)));
        app.cx.run_until_parked();
    };
    // The step to read goes on to the one to play.
    say(&mut app, "next");
    assert_eq!(app.status(), "Your turn");
    app.find("lesson-previous");
    // A wrong move is refused as a dragged one is.
    say(&mut app, "bishop c four");
    say(&mut app, "confirm");
    wait_for_label(&mut app, "status-banner", "Not the move — try again");
    say(&mut app, "bishop b five");
    say(&mut app, "confirm");
    wait_for_label(&mut app, "status-banner", "Checkmate");
    say(&mut app, "retry");
    assert_eq!(app.status(), "Your turn");
    say(&mut app, "back");
    app.wait_gone("lesson-previous");
    say(&mut app, "next");
    say(&mut app, "bishop b five");
    say(&mut app, "confirm");
    wait_for_label(&mut app, "status-banner", "Checkmate");
    say(&mut app, "next");
    app.wait_for("the next chapter", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("status-banner")
            .is_none_or(|banner| banner.label() != Some("Checkmate"))
    });
}

/// Regression: an Endgames lesson and an endgame drill sized their panel for two player lines,
/// so it ran 44 px past the move box's row under the board.
#[gpui_kit::test]
fn the_endgame_panels_end_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.click("card-checkmate-patterns-2");
    app.click("training-cp2-balestra");
    app.find("lesson-panel");
    super::puzzles::panel_ends_with_column(&mut app, "lesson-panel", "lesson-column");
    app.click("lesson-back");
    reveal(&mut app, "endgame-courses", "card-drills");
    app.click("card-drills");
    app.find("endgame-drill-panel");
    super::puzzles::panel_ends_with_column(&mut app, "endgame-drill-panel", "drill-column");
}

/// Return goes on through a lesson: past a step to read, and past a step once it is passed, but
/// not while it is being played.
#[gpui_kit::test]
fn return_goes_on_through_a_lesson(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    app.click("card-checkmate-patterns-2");
    app.click("training-cp2-balestra");
    app.find("lesson-next");
    app.click("chess-board");
    app.press("enter");
    assert_eq!(app.status(), "Your turn");
    app.press("enter");
    assert_eq!(app.status(), "Your turn", "not while it is being played");
    app.drag_square("d3", "b5", true);
    wait_for_label(&mut app, "status-banner", "Checkmate");
    app.click("chess-board");
    app.press("enter");
    app.wait_for("the next chapter", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("status-banner")
            .is_none_or(|banner| banner.label() != Some("Checkmate"))
    });
}

/// Guess the move: a pasted game is guessed through as White, each guess scored against the
/// move played and otherwise by the scripted engine (+31 for whoever is to move, so a move it
/// does not list loses 62 centipawns: playable, one point, and for the move played an inaccuracy,
/// marked but still the answer), with a total at the end.
#[gpui_kit::test]
fn a_pasted_game_is_guessed_through_and_scored(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Guess);
    assert!(!app.enabled("guess-start"));
    app.click_label("Game PGN");
    app.type_text("[White \"Morphy\"]\n[Black \"Duke\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *");
    app.click("guess-start");
    app.find("chess-board");
    wait_for_label(&mut app, "guess-score", "0 points · 0 of 0 matched");

    // The move played scores full points, and Black's reply follows.
    app.drag_square("e2", "e4", true);
    wait_for_label(&mut app, "status-banner", "e4 ✓");
    app.wait_for_moves(&["e4", "e5"]);
    wait_for_label(&mut app, "guess-score", "5 points · 1 of 1 matched");

    // Another move is judged by the engine.
    app.drag_square("d2", "d4", true);
    wait_for_label(&mut app, "status-banner", "Played Nf3?!");
    app.wait_for_moves(&["e4", "e5", "Nf3?!", "Nc6"]);
    wait_for_label(&mut app, "guess-score", "6 points · 1 of 2 matched");

    // The last guess ends the game with how close it came.
    app.drag_square("f1", "b5", true);
    app.wait_for_moves(&["e4", "e5", "Nf3?!", "Nc6", "Bb5?!", "a6"]);
    wait_for_label(&mut app, "status-banner", "Close");
    wait_for_label(&mut app, "guess-score", "11 points · 2 of 3 matched");

    // Again starts the same game over; Another game goes back to choosing one.
    app.click("guess-restart");
    wait_for_label(&mut app, "guess-score", "0 points · 0 of 0 matched");
    app.click("guess-another");
    app.find("guess-start");
}

/// Start guessing `pgn` as White, pasted in.
pub(super) fn guess_game(app: &mut Harness, pgn: &str) {
    tab(app, crate::pages::practice::Tab::Guess);
    app.click_label("Game PGN");
    app.type_text(pgn);
    app.click("guess-start");
    app.find("chess-board");
}

/// A move said aloud is a guess, as one typed or played on the board, with Voice beside the
/// move box as on the game pages.
#[gpui_kit::test]
fn a_spoken_move_makes_a_guess(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    guess_game(&mut app, "1. e4 e5 2. Nf3 Nc6 *");
    app.find(("guess-voice", 0usize));
    let guess = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).guess())
            .expect("the guess drill")
    });
    // Settings ask to confirm a spoken move, as in a game.
    for text in ["e four", "confirm"] {
        app.cx
            .update(|cx| guess.update(cx, |guess, cx| guess.hear_for_test(text, cx)));
    }
    wait_for_label(&mut app, "status-banner", "e4 ✓");
    app.wait_for_moves(&["e4", "e5"]);
}

/// A game opened for guessing elsewhere (the Masters explorer) lands on the tab, as the side asked
/// for, and a PGN that is not a game is refused.
#[gpui_kit::test]
fn a_game_opened_for_guessing_starts_as_its_side(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    app.with_window(|window, cx| {
        crate::pages::practice::guess_moves(
            "1. d4 d5 2. c4 *",
            Some(shakmaty::Color::Black),
            window,
            cx,
        )
    });
    assert_eq!(
        app.find(super::tab(
            "practice-tabs",
            crate::pages::practice::Tab::Guess
        ))
        .selected(),
        Some(true)
    );
    // White's first move is played for Black to answer.
    app.wait_for_moves(&["d4"]);
    app.drag_square("d7", "d5", false);
    // Not `d5?! ✓`: that banner lasts only until White's reply ends the game, and a busy Windows
    // runner looked after the summary had replaced it (2026-11-10). The move list keeps the glyph.
    app.wait_for_moves(&["d4", "d5?!", "c4"]);
    wait_for_label(&mut app, "status-banner", "Spot on");

    app.click("guess-another");
    app.click_label("Game PGN");
    app.type_text("not a game");
    app.click("guess-start");
    wait_for_label(&mut app, "guess-error", "That game has no moves");
}

/// A guess made before the core says whether the engine is installed waits for that answer and is
/// then judged by the engine. It was judged at once as if there were no engine: Windows CI showed
/// `d5` where the engine marks `d5?!` (2026-11-10, `a_game_opened_for_guessing_starts_as_its_side`).
#[gpui_kit::test]
fn a_guess_before_the_engine_answers_waits_for_it(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Guess);
    let guess = app
        .cx
        .update(|cx| crate::shell::view::<crate::pages::practice::PracticePage>(cx))
        .and_then(|practice| app.cx.update(|cx| practice.read(cx).guess()))
        .expect("the Guess the move tab");
    app.wait_for("the engine's status", |_, cx| {
        guess.update(cx, |guess, _| guess.engine_status_known(false))
    });
    // The core's answer not in yet, as on a busy runner.
    app.cx
        .update(|cx| guess.update(cx, |guess, _| guess.engine_status_known(true)));
    app.with_window(|window, cx| {
        crate::pages::practice::guess_moves(
            "1. d4 d5 2. c4 *",
            Some(shakmaty::Color::Black),
            window,
            cx,
        )
    });
    app.wait_for_moves(&["d4"]);
    app.drag_square("d7", "d5", false);
    assert_eq!(app.moves(), ["d4"], "the guess waits for the engine");

    app.cx
        .update(|cx| guess.update(cx, |guess, cx| guess.answer_engine_status(true, cx)));
    app.wait_for_moves(&["d4", "d5?!", "c4"]);
}

/// The square colors trainer is a panel's width, not the page's.
#[gpui_kit::test]
fn the_square_colors_card_is_a_panels_width(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    let (width, height) = super::SIZES[2];
    app.cx.simulate_window_resize(
        app.window,
        gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
    );
    tab(&mut app, crate::pages::practice::Tab::Colors);
    let card = app.find("square-colors-card").bounds();
    assert!(
        card.size.width <= crate::play_layout::PANEL_MAX,
        "{:?} wide",
        card.size.width
    );
}

/// Guess the move without bringing a game: a famous one is guessed as its winner, Black's Game of the Century opening
/// with White's first move played.
#[gpui_kit::test]
fn a_famous_game_is_guessed_as_its_winner(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Guess);
    // The list is last on the page, under the cards that take a game of your own.
    let over_page = app.find("guess-start").bounds().center();
    app.scroll_point(over_page, gpui_kit::px(-4000.));
    app.click_label("The Game of the Century, Byrne–Fischer, 1956");
    app.wait_for_moves(&["Nf3"]);
    assert_eq!(app.find(("guess-side", 1usize)).selected(), Some(true));
}

/// A game from your databases is guessed through: the card lists the database's games, a player
/// typed narrows them to theirs, and a game picked is guessed as that player (Black here), with
/// White's first move played. With no database there is no card.
#[gpui_kit::test]
fn a_game_from_your_databases_is_guessed_as_its_player(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Guess);
    assert!(!app.shows("guess-databases"), "no database, no card");

    super::database::import_games(&mut app);
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Guess);
    app.find("guess-databases");
    super::database::wait_for_listed(
        &mut app,
        "the database's games",
        &[
            "Gukesh D against Carlsen, Magnus, 1/2-1/2",
            "Carlsen, Magnus against Gukesh D, 1-0",
            "Smith against Jones, 0-1",
        ],
    );
    app.click_label("Player");
    app.type_text("Carlsen");
    super::database::wait_for_listed(
        &mut app,
        "Carlsen's games",
        &[
            "Gukesh D against Carlsen, Magnus, 1/2-1/2",
            "Carlsen, Magnus against Gukesh D, 1-0",
        ],
    );
    // The draw: guessed as Carlsen, Black, not as White as a draw is by its result.
    app.click_label("Gukesh D against Carlsen, Magnus, 1/2-1/2");
    app.wait_for_moves(&["Nf3"]);
    assert_eq!(app.find(("guess-side", 1usize)).selected(), Some(true));
}

/// The wheel over the database's games scrolls them and not the page around them, which GPUI
/// moved with them; once they are at their end, the page takes the wheel.
#[gpui_kit::test]
fn the_database_games_scroll_without_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    // More games than the list shows at once, newest first.
    let pgn: String = (1..=12)
        .map(|day| {
            format!(
                "[Date \"2024.01.{day:02}\"]\n[White \"White {day}\"]\n[Black \"Black {day}\"]\n\
                 [Result \"1-0\"]\n\n1. e4 e5 1-0\n\n"
            )
        })
        .collect();
    let listed: Vec<String> = (1..=12)
        .rev()
        .map(|day| format!("White {day} against Black {day}, 1-0"))
        .collect();
    let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
    super::database::import_pgn(&mut app, &pgn, &listed);
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Guess);
    super::database::wait_for_listed(&mut app, "the database's games", &listed);
    // The card is below the famous games: the page is scrolled to it, by its left edge, which
    // the list never comes under.
    let (edge, height) = app.with_window(|window, _| {
        let size = window.viewport_size();
        (
            gpui_kit::point(size.width * 0.3, size.height / 2.),
            size.height,
        )
    });
    for _ in 0..20 {
        if app.shows("guess-db-games") && app.find("guess-db-games").bounds().bottom() < height {
            break;
        }
        app.scroll_point(edge, gpui_kit::px(-200.));
    }

    let list = app.find("guess-db-games").bounds();
    let over = list.center();
    let page = |app: &mut Harness| app.find("guess-databases").bounds();
    // The last game's place in the card, which moves only when the games scroll.
    let last = |app: &mut Harness| {
        let card = page(app);
        app.with_window(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window
                .try_find(("guess-db-game", 11usize))
                .map(|row| row.bounds().top() - card.top())
        })
    };

    // A swipe over the games scrolls them, and not the page.
    let before = page(&mut app);
    let row = app.find(("guess-db-game", 4usize)).bounds();
    app.swipe(over, over, &[gpui_kit::px(-30.), gpui_kit::px(-30.)]);
    assert!(
        app.find(("guess-db-game", 4usize)).bounds().top() < row.top(),
        "the games scroll"
    );
    assert_eq!(
        page(&mut app),
        before,
        "the page holds still while the games scroll"
    );

    // A swipe past their end stops there, its momentum too: the page holds still.
    app.swipe(over, over, &[gpui_kit::px(-2000.), gpui_kit::px(-60.)]);
    assert_eq!(
        page(&mut app),
        before,
        "the page holds still past the games' end"
    );

    // The next swipe, begun with the games at their end, scrolls the page.
    app.swipe(over, over, &[gpui_kit::px(-60.)]);
    let moved = page(&mut app);
    assert!(
        moved.top() < before.top(),
        "begun at the games' end, a swipe scrolls the page"
    );

    // A swipe begun on the page keeps the page as the games pass under the pointer, and leaves
    // the games where they were.
    let held = last(&mut app);
    let above = gpui_kit::point(over.x, moved.top() - gpui_kit::px(20.));
    app.swipe(above, over, &[gpui_kit::px(40.), gpui_kit::px(40.)]);
    assert!(
        page(&mut app).top() > moved.top(),
        "the page scrolls back up"
    );
    assert_eq!(
        last(&mut app),
        held,
        "the games stay as the page's swipe passes over them"
    );
}

/// A Lichess player is looked up on Guess the move, and one of their games is guessed as them.
#[gpui_kit::test]
fn a_players_game_is_found_and_guessed_as_them(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _session) = Harness::signed_in_showcase(cx);
    app.with_window(|window, cx| crate::shell::open(Page::Practice, window, cx));
    tab(&mut app, crate::pages::practice::Tab::Guess);
    app.click_label("Lichess username");
    app.type_text("Showcase");
    app.press("enter");
    // Their latest game: White, a Ruy Lopez.
    app.click(("guess-player-game", 0usize));
    app.find("chess-board");
    assert_eq!(app.find(("guess-side", 0usize)).selected(), Some(true));
    app.drag_square("e2", "e4", true);
    app.wait_for_moves(&["e4", "e5"]);
    // Another game goes back to their games, and they are kept among the players looked up.
    app.click("guess-another");
    app.find(("guess-player-game", 1usize));
    let recent = app
        .cx
        .update(|cx| crate::player_search::recent(kchess_contracts::types::GameSite::Lichess, cx));
    assert_eq!(recent.first().map(String::as_str), Some("Showcase"));
}

/// Zen mode reaches the trainers that show it: the Zen button and Z hide the sidebar on Knight
/// paths, where both lit up and left it in place. A page without a zen layout keeps its sidebar.
#[gpui_kit::test]
fn zen_mode_hides_the_sidebar_in_a_trainer(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Knight);
    app.click("knight-start");
    app.find("sidebar");
    app.press("z");
    app.wait_gone("sidebar");
    app.press("z");
    app.find("sidebar");
    app.click("zen");
    app.wait_gone("sidebar");
    app.with_window(|window, cx| crate::shell::open(Page::Dashboard, window, cx));
    app.find("sidebar");
}

/// An opening chosen to train while Practice is not shown (Openings' Train) is built at once.
/// The trainer looked for new choices only while it was being drawn, rebuilding then.
#[gpui_kit::test]
fn an_opening_chosen_elsewhere_is_built_without_drawing_the_trainer(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Openings);
    let trainer = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).repertoire())
            .expect("the repertoire trainer")
    });
    app.open("Analysis board");
    app.cx.update(|cx| {
        let choice = crate::game::OpeningChoice {
            name: "Italian Game".into(),
            moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        };
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireOpening(Some(choice)),
        );
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireStudy(Some("opening".into())),
        );
    });
    app.cx.run_until_parked();
    assert_eq!(
        app.cx
            .update(|cx| trainer.read(cx).drilled_opening().map(str::to_string)),
        Some("Italian Game".to_string())
    );
}

/// Another window practised a repertoire: the open Openings tab has its misses. It read them
/// only once, when the tab was first opened.
#[gpui_kit::test]
fn repertoire_misses_from_another_window_are_read_here(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::check::{Position, RepertoireKey};
    let mut app = practice(cx);
    let miss = |app: &mut Harness, key: &str| {
        app.request(kchess_contracts::calls::RecordRepertoireMiss {
            key: RepertoireKey(key.into()),
            fen: Position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1".into()),
        });
    };
    miss(&mut app, "study1:white");
    tab(&mut app, crate::pages::practice::Tab::Openings);
    let trainer = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).repertoire())
            .expect("the repertoire trainer")
    });
    app.wait_for("the misses read on opening", |_, cx| {
        trainer.read(cx).missed_repertoires() == 1
    });
    miss(&mut app, "study2:black");
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::Repertoire]);
    app.wait_for("the other window's miss", |_, cx| {
        trainer.read(cx).missed_repertoires() == 2
    });
}

/// Regression: the trainer kept whichever read of the misses answered last. An earlier read
/// answering after a newer one, or after a miss this window recorded, put back the misses from
/// before them.
#[gpui_kit::test]
fn only_the_latest_read_of_the_repertoire_misses_counts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Openings);
    let trainer = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).repertoire())
            .expect("the repertoire trainer")
    });
    app.cx.update(|cx| {
        let choice = crate::game::OpeningChoice {
            name: "Italian Game".into(),
            moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        };
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireOpening(Some(choice)),
        );
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireStudy(Some("opening".into())),
        );
    });
    app.cx.run_until_parked();
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let missed = |keys: &[&str]| -> kchess_contracts::types::Library {
        let misses: serde_json::Map<_, _> = keys
            .iter()
            .map(|key| (key.to_string(), serde_json::json!({ fen: 1 })))
            .collect();
        serde_json::from_value(serde_json::json!({
            "studies": [], "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
            "repertoireMisses": misses, "repertoireSchedule": {},
        }))
        .expect("a library")
    };
    let read = |app: &mut Harness| {
        app.cx
            .update(|cx| trainer.update(cx, |t, _| t.start_misses_read()))
    };
    let answer = |app: &mut Harness, turn, library| {
        app.cx
            .update(|cx| trainer.update(cx, |t, cx| t.answer_misses_read(turn, library, cx)));
    };
    let count = |app: &mut Harness| app.cx.update(|cx| trainer.read(cx).missed_repertoires());

    // Two reads answer out of order.
    let (older, newer) = (read(&mut app), read(&mut app));
    answer(&mut app, newer, missed(&["a:white", "b:white"]));
    answer(&mut app, older, missed(&["a:white"]));
    assert_eq!(count(&mut app), 2, "the older read answered last");

    // A read sent before this window's own miss answers after it.
    let before = read(&mut app);
    app.cx
        .update(|cx| trainer.update(cx, |t, cx| t.miss_at(fen.to_string(), cx)));
    // Shown at once beside the two read above; the core's answer has the profile's one alone.
    app.wait_for("the core's answer to the miss", |_, cx| {
        trainer.read(cx).missed_repertoires() == 1
    });
    answer(&mut app, before, missed(&[]));
    assert_eq!(count(&mut app), 1, "a read from before the miss");
}

/// Each write of the repertoire misses answers with them all, in any order: a miss's answer from
/// before Forget mistakes, arriving after it, put the forgotten misses back.
#[gpui_kit::test]
fn an_earlier_miss_answer_does_not_undo_forget_mistakes(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Openings);
    let trainer = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).repertoire())
            .expect("the repertoire trainer")
    });
    app.cx.update(|cx| {
        let choice = crate::game::OpeningChoice {
            name: "Italian Game".into(),
            moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        };
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireOpening(Some(choice)),
        );
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireStudy(Some("opening".into())),
        );
    });
    app.cx.run_until_parked();
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let early = app.hold_answers::<kchess_contracts::calls::RecordRepertoireMiss>();
    app.cx
        .update(|cx| trainer.update(cx, |t, cx| t.miss_at(fen.to_string(), cx)));
    early.stop_holding();
    assert!(app.enabled("forget-mistakes"));
    app.click("forget-mistakes");
    app.wait_for("the misses forgotten", |_, cx| {
        trainer.read(cx).missed_repertoires() == 0
    });
    early.release();
    app.holds_for_a_while("no misses", |_, cx| {
        trainer.read(cx).missed_repertoires() == 0
    });
}

/// Answering a drill answers with every drill, its next visit scheduled; a read of the drills
/// from before it, arriving after, made the drill due again.
#[gpui_kit::test]
fn an_earlier_mistakes_read_does_not_undo_an_answer(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    // The tablebases judge the review, so its blunder is a drill whatever the engine says.
    let mut app = Harness::start_with(cx, with_tablebases);
    app.open("Analysis board");
    super::analysis::import(
        &mut app,
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n1. Ra2+ Kxa2 1/2-1/2",
    );
    app.wait_gone("import-run");
    app.click("Review");
    app.click("review-start");
    app.wait_for("the review to finish", |window, _| {
        window.try_find("practice-review-mistakes").is_some()
            && window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
    });
    app.click("practice-review-mistakes");
    let mut drills = Vec::new();
    for _ in 0..100 {
        drills = app.request(kchess_contracts::calls::Mistakes {});
        if !drills.is_empty() {
            break;
        }
        app.settle();
    }
    assert!(!drills.is_empty(), "the review's mistakes as drills");
    drills.sort_by(|a, b| a.due_at_ms().total_cmp(&b.due_at_ms()));
    let solution = drills[0].solution.clone();
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    let total = drills.len();
    app.wait_for("the drills", |_, cx| mistakes.read(cx).due_count() == total);
    app.click("practice-due");
    let early = app.hold_answers::<kchess_contracts::calls::Mistakes>();
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::Drills]);
    early.stop_holding();
    let white_at_bottom = app.white_at_bottom();
    for uci in solution.iter().step_by(2) {
        app.drag_square(&uci[0..2], &uci[2..4], white_at_bottom);
        app.settle();
    }
    app.wait_for("the drill answered", |_, cx| {
        mistakes.read(cx).due_count() == total - 1
    });
    early.release();
    app.holds_for_a_while("the answered drill not due", |_, cx| {
        mistakes.read(cx).due_count() == total - 1
    });
}

/// Another window added or answered drills: the open Mistakes tab lists the profile's. It kept
/// the drills it had until the tab was opened again.
#[gpui_kit::test]
fn drills_changed_in_another_window_show_here_too(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    let mistakes = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer")
    });
    // A drill this window lists that the profile no longer has.
    app.cx.update(|cx| {
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "gone",
                    "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                    "solution": ["h5f7"],
                })],
                cx,
            )
        })
    });
    app.find("practice-due");
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::Drills]);
    app.wait_gone("practice-due");
}

/// Regression: Knight paths sized its panel for two player lines its board doesn't have, so it ran
/// 88 px past the board; Coordinates and Knight paths now have the square box's row under the
/// board, and the panel ends with that row in Find and Name the square alike.
#[gpui_kit::test]
fn the_drill_panels_end_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    use super::puzzles::panel_ends_with_column;
    let mut app = practice(cx);
    panel_ends_with_column(&mut app, "coordinates-panel", "coordinates-column");
    app.click(("coordinates-mode", 1usize));
    panel_ends_with_column(&mut app, "coordinates-panel", "coordinates-column");
    tab(&mut app, crate::pages::practice::Tab::Knight);
    panel_ends_with_column(&mut app, "knight-panel", "knight-column");
}

/// Regression: Guess the move sized its panel for two player lines, so it ran 44 px past the move
/// box's row under the board.
#[gpui_kit::test]
fn the_guess_panel_ends_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    guess_game(&mut app, "1. e4 e5 2. Nf3 Nc6 *");
    super::puzzles::panel_ends_with_column(&mut app, "guess-panel", "guess-column");
}

/// Regression: Your mistakes sized its panel for two player lines its puzzle board doesn't have,
/// so the panel ran 44 px past the move box under the board.
#[gpui_kit::test]
fn the_mistakes_panel_ends_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Mistakes);
    app.find("review-a-game");
    app.cx.update(|cx| {
        let mistakes = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).mistakes())
            .expect("the mistakes trainer");
        mistakes.update(cx, |mistakes, cx| {
            mistakes.seed(
                vec![serde_json::json!({
                    "id": "panel-height",
                    "fen": "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
                    "solution": ["g1f3"],
                    "dueAt": 0,
                })],
                cx,
            )
        });
    });
    app.click("practice-due");
    app.find("mistakes-panel");
    super::puzzles::panel_ends_with_the_board(&mut app, "mistakes-panel");
}
