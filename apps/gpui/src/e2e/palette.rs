//! Quick Pick (⌘K, ⇧⌘P) and the interface zoom shortcuts.

use super::Harness;
use crate::pages::Page;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use serde_json::json;

/// Whether a result with this name is listed.
fn lists(app: &mut Harness, name: &str) -> bool {
    app.with_window(|window, _| {
        (0..64usize)
            .map_while(|index| window.try_find(("palette-item", index)))
            .any(|item| item.label() == Some(name))
    })
}

/// Wait until a result with this name is listed.
fn wait_until_listed(app: &mut Harness, name: &str) {
    app.wait_for(&format!("{name:?} to be listed"), |window, _| {
        !window.find_all_by_label(name).is_empty()
    });
}

/// Wait until the best result is named `name`.
pub(super) fn wait_for_first(app: &mut Harness, name: &str) {
    app.wait_for(&format!("{name:?} as the first result"), |window, _| {
        window
            .try_find(("palette-item", 0usize))
            .is_some_and(|item| item.label() == Some(name))
    });
}

pub(super) fn wait_until_closed(app: &mut Harness) {
    app.wait_for("the palette to close", |window, _| {
        window.try_find(("palette-item", 0usize)).is_none()
    });
}

/// Run a command from Quick Pick, found by its name.
fn run_command(app: &mut Harness, name: &str) {
    app.press("secondary-k");
    app.type_text(&format!(">{name}"));
    wait_for_first(app, name);
    app.press("enter");
    wait_until_closed(app);
}

/// Watch a Lichess TV channel by pasting its link, and wait for its game.
fn watch_tv(app: &mut Harness, channel: &str) {
    app.press("secondary-k");
    app.type_text(&format!("https://lichess.org/tv/{channel}"));
    wait_for_first(app, "Watch this TV channel");
    app.press("enter");
    wait_until_closed(app);
    app.find("watch-stop");
}

#[gpui_kit::test]
fn quick_pick_opens_with_its_modes_and_closes_on_escape(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    assert!(!lists(&mut app, "Run a command"));
    app.press("secondary-k");
    for mode in ["Run a command", "Find a player", "Change a setting"] {
        app.click_label(mode);
        // A mode row switches the mode and leaves the palette open.
        app.press("backspace");
    }
    app.press("escape");
    wait_until_closed(&mut app);
}

#[gpui_kit::test]
fn a_press_beside_the_open_box_closes_it(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("puzzles");
    wait_for_first(&mut app, "Puzzles");
    // The title bar's empty side, left of the box (its icon and padding are 32px): nothing
    // there takes the focus.
    let field = app.with_window(|window, _| {
        window
            .try_find_by_label("Search pages and commands")
            .expect("the search field")
            .bounds()
    });
    app.click_point(gpui_kit::point(
        field.origin.x - gpui_kit::px(52.),
        field.center().y,
    ));
    wait_until_closed(&mut app);
    // It gave up the focus too: typing does not reopen it.
    app.type_text("p");
    assert!(!lists(&mut app, "Puzzles"));
}

#[gpui_kit::test]
fn a_page_is_found_by_name_and_opened(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("puzzles");
    wait_for_first(&mut app, "Puzzles");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Puzzles);
}

#[gpui_kit::test]
fn acronyms_and_several_words_find_pages_and_commands(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("otb");
    wait_for_first(&mut app, "Over the board");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Local);

    app.press("secondary-k");
    app.type_text("stockfish black");
    app.wait_for("a Stockfish game as the first result", |window, _| {
        window.try_find(("palette-item", 0usize)).and_then(|item| {
            item.label()
                .map(|label| label.starts_with("Play Stockfish"))
        }) == Some(true)
    });
}

#[gpui_kit::test]
fn renamed_settings_categories_are_found_by_their_old_names(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    for (old, name) in [
        ("app theme", "Themes"),
        ("my accounts", "Accounts"),
        ("analysis", "Cloud evaluation"),
    ] {
        app.press("secondary-k");
        app.type_text(old);
        wait_until_listed(&mut app, name);
        app.press("escape");
        wait_until_closed(&mut app);
    }
}

#[gpui_kit::test]
fn commands_are_run_from_the_command_mode(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.click_label("Run a command");
    wait_until_listed(&mut app, "New analysis board");
    app.type_text(" new analysis");
    wait_for_first(&mut app, "New analysis board");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Analysis);

    // The shortcut opens straight into the commands; Backspace goes back to searching pages.
    app.press("shift-secondary-p");
    wait_until_listed(&mut app, "New analysis board");
    assert!(!lists(&mut app, "Home"));
    app.press("backspace");
    wait_until_listed(&mut app, "Run a command");
}

#[gpui_kit::test]
fn a_setting_is_changed_from_the_palette_and_saved(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    assert_eq!(app.saved_settings()["soundEnabled"], json!(true));
    app.press("secondary-k");
    app.type_text("#sound");
    wait_for_first(&mut app, "Sound");
    app.click(("palette-item", 0usize));
    wait_until_closed(&mut app);
    app.wait_for_saved("soundEnabled", json!(false));
}

#[gpui_kit::test]
fn a_piece_set_is_chosen_from_the_palette(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("#pieces merida");
    wait_for_first(&mut app, "Pieces: Merida");
    app.click(("palette-item", 0usize));
    wait_until_closed(&mut app);
    app.wait_for_saved("pieceSet", json!("merida"));
}

#[gpui_kit::test]
fn the_commands_used_last_are_offered_first_and_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    assert!(!lists(&mut app, "New analysis board"));
    app.press("escape");
    wait_until_closed(&mut app);

    app.press("shift-secondary-p");
    app.type_text(" new analysis");
    wait_for_first(&mut app, "New analysis board");
    app.press("enter");
    wait_until_closed(&mut app);

    app.press("secondary-k");
    wait_until_listed(&mut app, "New analysis board");
    app.press("escape");
    wait_until_closed(&mut app);

    // A restart keeps it.
    let mut app = app.restart();
    app.press("secondary-k");
    wait_until_listed(&mut app, "New analysis board");
}

/// The analysis board opens only once it has read its saved session. Quick Pick opened again
/// before that answer was closed by the board taking the keys as it opened, so the person's
/// search was lost (`the_commands_used_last_are_offered_first_and_kept` timed out under load).
#[gpui_kit::test]
fn a_page_opening_after_its_read_leaves_quick_pick_open(cx: &mut gpui_kit::TestAppContext) {
    use crate::game::session::{Resumes, SessionSaver};
    let mut app = Harness::start(cx);
    let board = app.with_window(|window, cx| {
        kchess_ui_nav::shell::made::<crate::pages::analysis::AnalysisPage>(window, cx)
            .expect("the analysis board")
    });
    app.wait_for("the board's saved session to be read", |_, cx| {
        board.update(cx, |page, _| page.saver().loaded())
    });
    // As on a slow profile: the read has not answered yet.
    app.cx
        .update(|cx| board.update(cx, |page, _| page.saver().forget()));

    run_command(&mut app, "New analysis board");
    app.press("secondary-k");
    app.type_text("puz");
    wait_for_first(&mut app, "Puzzles");
    app.with_window(|window, cx| {
        board.update(cx, |page, cx| SessionSaver::answer(page, window, cx))
    });
    app.wait_for_page(Page::Analysis);
    // Still searching: the board opened behind Quick Pick, which keeps the keys.
    assert!(lists(&mut app, "Puzzles"));
    app.type_text("zles");
    wait_for_first(&mut app, "Puzzles");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Puzzles);
}

#[gpui_kit::test]
fn the_interface_zoom_steps_with_the_keys_and_is_kept(cx: &mut gpui_kit::TestAppContext) {
    use crate::interface_zoom::{Setting, setting as chosen};
    fn setting(app: &mut Harness) -> Setting {
        app.cx.update(|cx| chosen(cx))
    }
    fn wait_for_setting(app: &mut Harness, wanted: Setting) {
        app.wait_for(&format!("the zoom to be {wanted:?}"), |_, cx| {
            chosen(cx) == wanted
        });
    }

    let mut app = Harness::start(cx);
    assert_eq!(setting(&mut app), Setting::Auto);
    let start = app.with_window(|window, cx| crate::interface_zoom::percent(window, cx));

    app.press("secondary-=");
    let larger = crate::interface_zoom::step(start, 1);
    wait_for_setting(&mut app, Setting::Percent(larger));
    app.wait_for_view_preference(crate::prefs::ViewPreference::InterfaceZoom(Some(larger)));

    app.press("secondary--");
    app.press("secondary--");
    let smaller = crate::interface_zoom::step(start, -1);
    wait_for_setting(&mut app, Setting::Percent(smaller));
    app.wait_for_view_preference(crate::prefs::ViewPreference::InterfaceZoom(Some(smaller)));

    // The choice is there again after a restart, and ⌘0 goes back to Auto.
    let mut app = app.restart();
    assert_eq!(setting(&mut app), Setting::Percent(smaller));
    app.press("secondary-0");
    wait_for_setting(&mut app, Setting::Auto);
    app.wait_for_view_preference(crate::prefs::ViewPreference::InterfaceZoom(None));
    // The core keeps it: the app writes no file of its own.
    let profile = app.profile.as_ref().expect("the profile").path();
    assert!(!profile.join("interface-zoom.json").exists());
}

/// A FEN typed or pasted into Quick Pick is analysed or edited from there; a Lichess game link
/// or numbered moves open that game, and a profile link that player.
#[gpui_kit::test]
fn a_pasted_position_or_game_link_opens_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
    wait_for_first(&mut app, "Analyse this position");
    assert!(lists(&mut app, "Edit this position"));
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Analysis);
    // Only this position's king reaches d2.
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Kd2");
    app.press("enter");
    app.find("tree-e1d2");

    app.press("secondary-k");
    app.type_text(&format!(
        "lichess.org/{}#2",
        super::fake_lichess::LINKED_GAME
    ));
    wait_for_first(&mut app, "Open this game on the analysis board");
    app.press("enter");
    wait_until_closed(&mut app);
    // The board held unsaved moves, so it asks first.
    app.click("replace-analysis-discard");
    app.find("tree-e2e4 e7e5 g1f3 b8c6 f1b5 a7a6");
    assert_eq!(app.find("tree-e2e4 e7e5").selected(), Some(true));

    // A profile link opens that player.
    app.press("secondary-k");
    app.type_text("https://lichess.org/@/SomeIm/perf/blitz");
    wait_for_first(&mut app, "Open SomeIm's profile");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Players);

    // Numbered moves open as a game, at its last move.
    app.press("secondary-k");
    app.type_text("1. d4 d5 2. c4");
    wait_for_first(&mut app, "Analyse these moves");
    app.press("enter");
    wait_until_closed(&mut app);
    app.click("replace-analysis-discard");
    assert_eq!(app.find("tree-d2d4 d7d5 c2c4").selected(), Some(true));
}

/// A Lichess broadcast link opens on Watch → Broadcasts: a round's link at that round, though
/// the tournament would open at its live one.
#[gpui_kit::test]
fn a_pasted_broadcast_link_opens_its_round(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::{BROADCAST_ROUNDS, BROADCAST_TOUR};
    let mut app = Harness::start(cx);
    let wait_for_round = |app: &mut Harness, wanted: &str| {
        let wanted = wanted.to_string();
        app.wait_for(&format!("round {wanted}"), move |_, cx| {
            crate::shell::view::<crate::pages::watch::WatchPage>(cx)
                .is_some_and(|watch| watch.read(cx).broadcast_round() == wanted)
        });
    };

    app.press("secondary-k");
    app.type_text(&format!(
        "https://lichess.org/broadcast/kchess-open/round-1/{}",
        BROADCAST_ROUNDS[0]
    ));
    wait_for_first(&mut app, "Watch this broadcast");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Watch);
    wait_for_round(&mut app, BROADCAST_ROUNDS[0]);
    assert_eq!(
        app.find(super::tab(
            "watch-tabs",
            crate::pages::watch::Tab::Broadcasts
        ))
        .selected(),
        Some(true)
    );

    // The tournament's own link opens it at its live round.
    app.press("secondary-k");
    app.type_text(&format!(
        "lichess.org/broadcast/kchess-open/{BROADCAST_TOUR}"
    ));
    wait_for_first(&mut app, "Watch this broadcast");
    app.press("enter");
    wait_until_closed(&mut app);
    wait_for_round(&mut app, BROADCAST_ROUNDS[1]);
}

/// A broadcast's open board offers its buttons in Quick Pick: back to all boards, and on to the
/// analysis board, which leaves Watch while its page is the one acting.
#[gpui_kit::test]
fn a_broadcast_board_is_analysed_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::BROADCAST_ROUNDS;
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text(&format!(
        "https://lichess.org/broadcast/kchess-open/round-1/{}",
        BROADCAST_ROUNDS[0]
    ));
    wait_for_first(&mut app, "Watch this broadcast");
    app.press("enter");
    wait_until_closed(&mut app);
    let open_board = |app: &mut Harness| {
        app.click(("broadcast-cell", 0usize));
        app.find("broadcast-analyse");
    };
    open_board(&mut app);

    app.press("secondary-k");
    app.type_text(">");
    wait_for_first(&mut app, "Flip board");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..6usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    assert_eq!(&listed[..3], ["Flip board", "All boards", "Analyse"]);
    app.type_text("All boards");
    wait_for_first(&mut app, "All boards");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_gone("broadcast-analyse");

    // Escape steps back too: from a board to all boards.
    open_board(&mut app);
    app.press("escape");
    app.wait_gone("broadcast-analyse");
    app.find("broadcast-back");

    open_board(&mut app);
    app.press("secondary-k");
    app.type_text(">Analyse");
    wait_for_first(&mut app, "Analyse");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Analysis);
    assert_eq!(app.find("tree-e2e4 e7e5 g1f3").selected(), Some(true));
}

/// Escape leaves a broadcast for the list of them, as its back button does.
#[gpui_kit::test]
fn escape_leaves_a_broadcast(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::BROADCAST_ROUNDS;
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text(&format!(
        "https://lichess.org/broadcast/kchess-open/round-1/{}",
        BROADCAST_ROUNDS[0]
    ));
    wait_for_first(&mut app, "Watch this broadcast");
    app.press("enter");
    wait_until_closed(&mut app);
    app.find("broadcast-back");
    app.press("escape");
    app.wait_gone("broadcast-back");
}

/// A Lichess tournament link opens the event on the Tournaments page, signed in or not.
#[gpui_kit::test]
fn a_pasted_tournament_link_opens_the_event(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::ARENA;
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text(&format!("https://lichess.org/tournament/{ARENA}"));
    wait_for_first(&mut app, "Open this tournament");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Tournaments);
    app.find("tournament-join");
    // The event's own actions are in Quick Pick too, with the header's.
    app.press("secondary-k");
    app.type_text(">");
    wait_for_first(&mut app, "All tournaments");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..6usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    assert!(
        listed.iter().any(|label| label == "Create arena"),
        "{listed:?}"
    );
    app.press("escape");
    wait_until_closed(&mut app);
    app.press("secondary-k");
    app.type_text(">All tournaments");
    wait_for_first(&mut app, "All tournaments");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_gone("tournament-join");
    app.find(("tournaments-filter", 0usize));
}

/// A Lichess TV link opens that channel on Watch → TV, from whichever tab was showing.
#[gpui_kit::test]
fn a_pasted_tv_link_watches_its_channel(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::shell::open(Page::Watch, window, cx));
    app.click(super::tab(
        "watch-tabs",
        crate::pages::watch::Tab::Broadcasts,
    ));
    app.press("secondary-k");
    app.type_text("https://lichess.org/tv/racingKings");
    wait_for_first(&mut app, "Watch this TV channel");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Watch);
    assert_eq!(
        app.find(super::tab("watch-tabs", crate::pages::watch::Tab::Tv))
            .selected(),
        Some(true)
    );
    app.wait_for("the channel to be kept", |_, cx| {
        crate::prefs::get(cx)
            .watch_channel
            .clone()
            .unwrap_or_default()
            == "racingKings"
    });
}

/// On the analysis board, Quick Pick copies the position and flips the board, as its menu and F do.
#[gpui_kit::test]
fn the_analysis_boards_actions_are_in_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    app.find("chess-board");
    app.click_square("e2", true);
    app.click_square("e4", true);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(label);
        wait_for_first(app, label);
        app.press("enter");
        wait_until_closed(app);
    };
    run(&mut app, "Copy FEN");
    assert_eq!(
        app.cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
    );
    run(&mut app, "Flip board");
    // Black's pawn is now at the board's bottom.
    app.click_square("e7", false);
    app.click_square("e5", false);
    assert_eq!(app.find("tree-e2e4 e7e5").selected(), Some(true));
}

/// On Play with computer, Quick Pick takes back a move only when the Take back button would.
#[gpui_kit::test]
fn a_computer_game_takes_back_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Play with computer");
    super::computer::wait_playable(&mut app);
    // Before a move there is nothing to take back: the page's actions lead the list without it.
    let shown = |app: &mut Harness| {
        app.press("secondary-k");
        app.type_text(">");
        wait_for_first(app, "Zen mode");
        let labels: Vec<String> = app.with_window(|window, _| {
            (0..6usize)
                .filter_map(|index| window.try_find(("palette-item", index)))
                .filter_map(|item| item.label().map(str::to_string))
                .collect()
        });
        app.press("escape");
        wait_until_closed(app);
        labels
    };
    let before = shown(&mut app);
    assert!(before.contains(&"New game".to_string()), "{before:?}");
    assert!(!before.contains(&"Take back".to_string()), "{before:?}");

    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.press("secondary-k");
    app.type_text(">Take back");
    wait_for_first(&mut app, "Take back");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_moves(&[]);
    assert!(!app.enabled("takeback"));
}

/// Over the board, Quick Pick offers the panel's actions as they apply, and runs them.
#[gpui_kit::test]
fn a_game_over_the_board_is_drawn_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    app.find("chess-board");
    let shown = |app: &mut Harness| {
        app.press("secondary-k");
        app.type_text(">");
        wait_for_first(app, "Zen mode");
        let labels: Vec<String> = app.with_window(|window, _| {
            (0..10usize)
                .filter_map(|index| window.try_find(("palette-item", index)))
                .filter_map(|item| item.label().map(str::to_string))
                .collect()
        });
        app.press("escape");
        wait_until_closed(app);
        labels
    };
    let before = shown(&mut app);
    assert!(before.contains(&"Flip board".to_string()), "{before:?}");
    assert!(!before.contains(&"Draw".to_string()), "{before:?}");
    assert!(!before.contains(&"Take back".to_string()), "{before:?}");

    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    let during = shown(&mut app);
    for label in ["Take back", "Draw", "Resign", "Copy PGN"] {
        assert!(during.contains(&label.to_string()), "{label}: {during:?}");
    }
    app.press("secondary-k");
    app.type_text(">Draw");
    wait_for_first(&mut app, "Draw");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_gone("local-draw");
    let after = shown(&mut app);
    assert!(!after.contains(&"Draw".to_string()), "{after:?}");
}

/// While a TV game is watched, Quick Pick offers its panel's actions, and Stop ends it.
#[gpui_kit::test]
fn a_watched_game_is_stopped_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::shell::open(Page::Watch, window, cx));
    let listed = |app: &mut Harness| -> Vec<String> {
        app.press("secondary-k");
        app.type_text(">");
        app.wait_for("the commands", |window, _| {
            window.try_find(("palette-item", 0usize)).is_some()
        });
        let labels = app.with_window(|window, _| {
            (0..6usize)
                .filter_map(|index| window.try_find(("palette-item", index)))
                .filter_map(|item| item.label().map(str::to_string))
                .collect()
        });
        app.press("escape");
        wait_until_closed(app);
        labels
    };
    assert!(!listed(&mut app).contains(&"Stop watching".to_string()));
    watch_tv(&mut app, "atomic");
    // An Atomic game goes to the analysis board too.
    let watching = listed(&mut app);
    assert!(watching.contains(&"Flip board".to_string()), "{watching:?}");
    assert!(watching.contains(&"Analyse".to_string()), "{watching:?}");
    run_command(&mut app, "Stop watching");
    assert!(!listed(&mut app).contains(&"Stop watching".to_string()));
}

/// A page's own toggle that is also a setting is listed once when searched for, not under both
/// This page and Settings.
#[gpui_kit::test]
fn zen_mode_is_found_once(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Play with computer");
    for query in [">zen", "zen"] {
        app.press("secondary-k");
        app.type_text(query);
        wait_for_first(&mut app, "Zen mode");
        let listed: Vec<String> = app.with_window(|window, _| {
            (0..12usize)
                .filter_map(|index| window.try_find(("palette-item", index)))
                .filter_map(|item| item.label().map(str::to_string))
                .collect()
        });
        assert_eq!(
            listed.iter().filter(|label| *label == "Zen mode").count(),
            1,
            "{query}: {listed:?}"
        );
        app.press("escape");
        wait_until_closed(&mut app);
    }
}

/// On every page, and every Practice trainer, no two different commands share an id: a recently
/// used entry is found again by its id, so a shared one would run the other command.
#[gpui_kit::test]
fn every_command_has_its_own_id_on_every_page(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    let labels: Vec<&str> = crate::pages::Page::in_sidebar()
        .map(|page| page.info().label)
        .collect();
    let check = |app: &mut Harness, place: &str| {
        let commands = app.cx.update(|cx| crate::palette::command_ids(cx));
        let mut seen = std::collections::HashMap::new();
        for (id, label) in &commands {
            let first = seen.entry(id.clone()).or_insert_with(|| label.clone());
            assert_eq!(first, label, "{place}: {id} names two commands");
        }
    };
    for label in labels {
        app.open(label);
        check(&mut app, label);
    }
    app.open("Practice");
    use crate::pages::PageTab as _;
    for &tab in crate::pages::practice::Tab::ALL {
        app.click(super::tab("practice-tabs", tab));
        check(&mut app, &format!("Practice tab {}", tab.info().label));
    }
}

/// Watch's tabs are in Quick Pick from any page, and switch an open Watch page too.
#[gpui_kit::test]
fn watch_tabs_open_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(label);
        wait_for_first(app, label);
        app.press("enter");
        wait_until_closed(app);
    };
    run(&mut app, "Broadcasts");
    app.wait_for_page(Page::Watch);
    assert_eq!(
        app.find(super::tab(
            "watch-tabs",
            crate::pages::watch::Tab::Broadcasts
        ))
        .selected(),
        Some(true)
    );
    run(&mut app, "Lichess TV");
    assert_eq!(
        app.find(super::tab("watch-tabs", crate::pages::watch::Tab::Tv))
            .selected(),
        Some(true)
    );
}

/// Watch's TV channels are in Quick Pick, but for the one already on.
#[gpui_kit::test]
fn a_tv_channel_is_chosen_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::watch::WatchPage;
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::shell::open(Page::Watch, window, cx));
    app.with_window(|_, cx| {
        let page = crate::shell::view::<WatchPage>(cx).expect("Watch");
        page.update(cx, |page, cx| {
            page.show_channels(
                [("best", "Top rated"), ("blitz", "Blitz")]
                    .map(|(key, label)| kchess_contracts::types::TvChannel {
                        key: key.into(),
                        label: label.into(),
                        game_id: None,
                        player: None,
                    })
                    .to_vec(),
                cx,
            )
        });
    });
    app.press("secondary-k");
    app.type_text(">Watch Blitz");
    wait_for_first(&mut app, "Watch Blitz");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for("the Blitz channel", |_, cx| {
        crate::prefs::get(cx)
            .watch_channel
            .clone()
            .unwrap_or_default()
            == "blitz"
    });
    app.press("secondary-k");
    app.type_text(">Watch");
    wait_for_first(&mut app, "Watch Top rated");
    assert!(!lists(&mut app, "Watch Blitz"));
}

/// The TV channel chosen last is the one watched, however fast the choices come. Each choice
/// asked the core to start its feed at once, and the core runs one feed at a time: under load the
/// earlier request could reach it last, so the page waited for a feed that had been replaced,
/// and the earlier one, stopped as stale, left none (2026.11.11).
#[gpui_kit::test]
fn the_tv_channel_chosen_last_is_watched(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    for _ in 0..10 {
        app.with_window(|window, cx| {
            crate::pages::watch::open_channel("atomic".into(), window, cx);
            crate::pages::watch::open_channel("rapid".into(), window, cx);
        });
        app.find("watch-stop");
        // The Rapid game, two moves in.
        app.find(("move", 1usize));
    }
}

/// A watched standard game opens on the analysis board, from its button and from Quick Pick:
/// leaving Watch tells the Watch page it is hidden, which must not happen while it runs the action.
#[gpui_kit::test]
fn a_watched_game_is_analysed_from_its_button_and_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let watch = |app: &mut Harness| {
        watch_tv(app, "rapid");
        // Its moves so far, once Lichess's export of the game has them.
        app.find(("move", 1usize));
    };
    watch(&mut app);
    app.click("watch-analyse");
    app.find("tree-e2e4 c7c5");

    watch(&mut app);
    app.press("secondary-k");
    app.type_text(">Analyse");
    wait_for_first(&mut app, "Analyse");
    app.press("enter");
    wait_until_closed(&mut app);
    // The first game is still on the analysis board, unsaved.
    app.click("replace-analysis-discard");
    app.wait_for_page(Page::Analysis);
    app.find("tree-e2e4 c7c5");
}

/// Paste outside a text field opens what was copied: moves on the analysis board, a FEN there
/// too; text that is neither leaves the page as it was, and a text field still takes its paste.
#[gpui_kit::test]
fn a_copied_game_is_opened_with_paste(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let copy = |app: &mut Harness, text: &str| {
        app.cx
            .write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.to_string()))
    };

    copy(&mut app, "hello");
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Puzzles);

    copy(&mut app, "1. e4 e5 2. Nf3");
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Analysis);
    app.find("tree-e2e4 e7e5 g1f3");

    // In Quick Pick's field the text is pasted as text.
    app.press("secondary-k");
    app.press("secondary-v");
    wait_for_first(&mut app, "Analyse these moves");
    app.press("escape");
    wait_until_closed(&mut app);

    copy(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1",
    );
    app.press("secondary-v");
    // The moves on the board are not saved: replacing them asks first.
    app.click_label("Don't save");
    app.wait_gone("tree-e2e4 e7e5 g1f3");
    app.click_square("d7", true);
    app.click_square("d5", true);
    app.find("tree-d7d5");
}

/// Copy outside a text field copies the board: the analysis board's game as PGN, the board
/// editor's position as FEN; a page with no board leaves the clipboard alone.
#[gpui_kit::test]
fn copy_outside_a_text_field_copies_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let copy = |app: &mut Harness, text: &str| {
        app.cx
            .write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.to_string()))
    };
    let copied = |app: &mut Harness| {
        app.cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default()
    };

    app.open("Puzzles");
    copy(&mut app, "kept");
    app.press("secondary-c");
    app.tick();
    assert_eq!(copied(&mut app), "kept");

    copy(&mut app, "1. e4 e5 2. Nf3");
    app.press("secondary-v");
    app.find("tree-e2e4 e7e5 g1f3");
    copy(&mut app, "kept");
    app.press("secondary-c");
    app.tick();
    assert!(
        copied(&mut app).contains("1. e4 e5 2. Nf3"),
        "{}",
        copied(&mut app)
    );

    app.open("Board editor");
    app.press("secondary-c");
    app.tick();
    assert_eq!(
        copied(&mut app),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );

    // A text field copies its own text.
    app.press("secondary-k");
    app.type_text("knight");
    app.press("secondary-a");
    app.press("secondary-c");
    app.tick();
    assert_eq!(copied(&mut app), "knight");
}

/// Find (⌘F) searches the page: on Openings it goes to the page's own search field, with what
/// was typed before selected so it is typed over; a page not showing one opens Quick Pick.
#[gpui_kit::test]
fn find_searches_the_page_or_opens_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let field = "Search openings";
    let typed = |app: &mut Harness| {
        app.with_window(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .try_find_by_label(field)
                .and_then(|field| field.value().map(str::to_string))
        })
    };
    app.open("Openings");
    app.press("secondary-f");
    app.type_text("Sicilian");
    app.tick();
    assert_eq!(typed(&mut app).as_deref(), Some("Sicilian"));
    app.press("secondary-f");
    app.type_text("French");
    app.tick();
    assert_eq!(typed(&mut app).as_deref(), Some("French"));

    // Watch keeps its broadcasts' field while TV is shown, but does not draw it.
    app.open("Watch");
    app.press("secondary-f");
    app.type_text("puzzles");
    wait_for_first(&mut app, "Puzzles");
}

/// Practice's Guess the move is in Quick Pick with its other trainers, and opens on its tab.
#[gpui_kit::test]
fn guess_the_move_opens_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::practice::Tab;
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("Guess the move");
    wait_for_first(&mut app, "Guess the move");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Practice);
    assert_eq!(
        app.find(super::tab("practice-tabs", Tab::Guess)).selected(),
        Some(true)
    );
}

/// A setting in Quick Pick is named as its Settings row is: it read "Show legal moves" and "Show
/// opening name" beside the rows' "Show possible moves" and "Show opening names".
#[gpui_kit::test]
fn quick_pick_names_settings_as_their_rows_do(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let commands = app.cx.update(|cx| crate::palette::command_ids(cx));
    let label = |id: &str| {
        commands
            .iter()
            .find(|(command, _)| command == id)
            .map(|(_, label)| label.as_str())
    };
    assert_eq!(label("setting:showLegalMoves"), Some("Show possible moves"));
    assert_eq!(label("setting:showOpeningName"), Some("Show opening names"));
    app.press("secondary-k");
    app.type_text("#legal moves");
    wait_for_first(&mut app, "Show possible moves");
}

/// A development build opens the component gallery from Quick Pick, in a window of its own.
#[gpui_kit::test]
fn the_component_gallery_opens_in_a_window_of_its_own(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let before = app.cx.update(|cx| cx.windows().len());
    run_command(&mut app, "Component gallery");
    app.cx.run_until_parked();
    let galleries = app.cx.update(|cx| {
        cx.windows()
            .into_iter()
            .filter(|window| {
                window
                    .downcast::<gpui_kit::base::Root>()
                    .and_then(|root| root.read(cx).ok())
                    .is_some_and(|root| {
                        root.view()
                            .clone()
                            .downcast::<kchess_ui::gallery::Gallery>()
                            .is_ok()
                    })
            })
            .count()
    });
    assert_eq!(app.cx.update(|cx| cx.windows().len()), before + 1);
    assert_eq!(galleries, 1, "the new window is the gallery");
}

/// Choosing among the results, with the arrow keys or the pointer, leaves them as they were:
/// every press and hover made each list again and read the pasted text anew (a whole game's
/// moves parsed each time). What they show
/// still follows the app while Quick Pick is open, without parsing the pasted text again.
#[gpui_kit::test]
fn choosing_a_result_does_not_search_again(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::settings::COORDINATES;
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
    wait_for_first(&mut app, "Analyse this position");
    let first = app.find(("palette-item", 0usize)).bounds();
    let second = app.find(("palette-item", 1usize)).bounds();
    // The app's start-up reads answered and adopted first: each one that changes what Quick Pick
    // lists makes its lists again, rightly, and on a loaded machine they can still be arriving
    // here (three during the choosing below on Linux CI, 2026-12-02).
    app.wait_for("the start-up reads answered", |_, cx| {
        cx.global::<crate::core::AppCore>().bridge.waiting() == 0
    });
    app.cx.run_until_parked();
    let made = crate::palette::made();
    for key in ["down", "down", "up", "down"] {
        app.press(key);
    }
    app.move_mouse(second.center());
    app.move_mouse(first.center());
    assert_eq!(crate::palette::made(), made);
    assert_eq!(app.find(("palette-item", 0usize)).selected(), Some(true));

    // A setting changed while it is open makes the lists again, from the text already read.
    app.cx.update(|cx| {
        crate::settings::change(cx, |settings| {
            let now = settings.frontend.coordinates;
            settings.frontend.coordinates = COORDINATES
                .into_iter()
                .map(|(mode, _)| mode)
                .find(|mode| *mode != now)
                .unwrap_or(now);
        })
    });
    app.cx.run_until_parked();
    let (lists, read) = crate::palette::made();
    assert!(lists > made.0, "the lists were not made again");
    assert_eq!(read, made.1, "the pasted text was read again");

    // The sidebar's command follows the sidebar.
    app.press("escape");
    wait_until_closed(&mut app);
    app.press("secondary-k");
    app.type_text(">sidebar");
    wait_for_first(&mut app, "Hide sidebar");
    app.with_window(crate::shell::toggle_sidebar);
    wait_for_first(&mut app, "Show sidebar");
}
