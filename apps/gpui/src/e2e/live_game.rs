use super::Harness;
use super::fake_lichess::Handle;

pub(super) fn in_a_game(cx: &mut gpui_kit::TestAppContext) -> (Harness, Handle) {
    let (app, lichess) = Harness::signed_in(cx, true);
    let mut app = app.restart();
    app.open("Play on Lichess");
    app.find("online-abort");
    (app, lichess)
}

pub(super) fn past_the_opening(cx: &mut gpui_kit::TestAppContext) -> (Harness, Handle) {
    let (mut app, lichess) = in_a_game(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4", "e5"]);
    lichess.lock().writes.clear();
    (app, lichess)
}

fn writes(lichess: &Handle) -> Vec<String> {
    lichess.lock().writes.clone()
}

#[gpui_kit::test]
fn an_opponents_draw_offer_is_accepted_and_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    {
        let mut session = lichess.lock();
        session.draw_offered = true;
        session.changed();
    }
    app.click("draw-accept");
    app.find("online-analyse");
    assert_eq!(writes(&lichess), ["POST /api/board/game/E2eGame1/draw/yes"]);
}

#[gpui_kit::test]
fn a_game_under_way_comes_to_the_board_when_signing_in(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, true);
    app.open("Play on Lichess");
    app.find("online-abort");
}

#[gpui_kit::test]
fn quick_pick_offers_a_draw_and_resigns_after_asking(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
    };
    run(&mut app, "Offer draw");
    app.click("ok");
    app.wait_gone("ok");
    let offered = lichess.clone();
    app.wait_for("the draw offer to reach Lichess", move |_, _| {
        offered
            .lock()
            .writes
            .contains(&"POST /api/board/game/E2eGame1/draw/yes".to_string())
    });
    run(&mut app, "Resign");
    app.click("cancel");
    app.wait_gone("cancel");
    assert!(
        !writes(&lichess)
            .iter()
            .any(|write| write.ends_with("/resign")),
        "{:?}",
        writes(&lichess)
    );
    assert!(app.shows("online-resign"));

    run(&mut app, "Flip board");
    app.wait_for("the board to turn round", |_, cx| {
        crate::online::handle(cx).read(cx).flipped
    });
    app.click(("move", 0usize));
    app.press("f");
    app.wait_for("the board to turn back", |_, cx| {
        !crate::online::handle(cx).read(cx).flipped
    });
}
