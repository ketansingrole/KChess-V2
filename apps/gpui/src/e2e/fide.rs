//! FIDE players on Players: the FIDE search lists the players a name matches under the field, a
//! result (picked, or the first one on Enter) opens their FIDE card with their rating history,
//! and a lichess.org/fide link or a FIDE id from another page opens the same card.

use super::Harness;
use super::fake_lichess::FIDE_PLAYER;
use crate::pages::Page;
use gpui_kit::test::TestQueryExt as _;

/// Players, online, searching FIDE's lists for the Erigaisis.
fn searching(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.online();
    app.open("Players");
    app.click(("players-site", 2usize));
    app.click_label("FIDE player");
    app.type_text("Erigaisi");
    app
}

/// Wait for the FIDE card of `FIDE_PLAYER`, with their ratings and a line in each time control.
fn wait_for_card(app: &mut Harness) {
    app.find("players-fide-card");
    assert_eq!(
        app.find("players-fide-standard").label(),
        Some("Standard 2746")
    );
    assert_eq!(app.find("players-fide-blitz").label(), Some("Blitz 2766"));
    // FIDE's history is drawn as a Lichess player's is: a chip per time control (under the
    // window's edge, so drawn rather than shown).
    app.wait_for("a chip per time control", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        ["speed-Standard", "speed-rapid", "speed-blitz"]
            .into_iter()
            .all(|chip| window.try_find(chip).is_some())
    });
    app.with_window(|window, _| {
        let field = window.try_find_by_label("FIDE player").expect("the field");
        assert_eq!(field.value(), Some("Erigaisi Arjun"));
    });
}

