use super::Harness;

fn board(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    app.find("chess-board");
    wait_resumed(&mut app);
    app
}

pub(super) fn wait_resumed(app: &mut Harness) {
    app.wait_for("the saved game to be read", |_, cx| {
        crate::shell::view::<crate::pages::local::LocalPage>(cx)
            .is_some_and(|page| page.read(cx).resumed())
    });
}

pub(super) fn type_moves(app: &mut Harness, moves: &[&str]) {
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
}

#[gpui_kit::test]
fn a_game_in_progress_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "c5", "Nf3"]);
    let mut app = app.restart();
    app.open("Over the board");
    app.wait_for_moves(&["e4", "c5", "Nf3"]);
    assert_eq!(app.side_to_move(), "Black");
}

#[gpui_kit::test]
fn quitting_an_idle_board_keeps_a_game_continued_elsewhere(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls;
    use kchess_contracts::check::SessionBase;
    use kchess_contracts::types::{SessionDocument, SessionKind};
    let mut app = board(cx);
    let read = app.request(calls::Session {
        kind: SessionKind::Local,
    });
    let mut game = kchess_domain::games::local::LocalGame::resume(None, 0.).expect("a new game");
    game.play("e2e4", 1.);
    game.play("e7e5", 2.);
    let continued = SessionDocument::Local(game.session(3.));
    app.request(calls::SaveSession {
        kind: SessionKind::Local,
        session: continued,
        based_on: Some(SessionBase::of(read.as_ref())),
    });

    let saved = std::rc::Rc::new(std::cell::Cell::new(false));
    app.cx.update({
        let saved = saved.clone();
        |cx| crate::quit::prepare_quit(cx, "Quit anyway", move |_| saved.set(true), |_| {})
    });
    app.wait_for("the quit's saves to succeed", |_, _| saved.get());
    assert!(!app.cx.has_pending_prompt());

    let mut app = app.restart();
    app.open("Over the board");
    app.wait_for_moves(&["e4", "e5"]);
}
