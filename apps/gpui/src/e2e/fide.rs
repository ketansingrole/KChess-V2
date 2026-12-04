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

/// The FIDE pill searches FIDE's lists: the players the name matches are listed under the field
/// with their title, federation and ratings, and the choice is kept for the next visit.
#[gpui_kit::test]
fn fide_players_are_listed_as_a_name_is_typed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = searching(cx);
    assert_eq!(
        app.find(("players-match", 0usize)).label(),
        Some("GM Erigaisi Arjun, IND · 2746 · 2740 · 2766")
    );
    assert_eq!(
        app.find(("players-match", 1usize)).label(),
        Some("Erigaisi Keerthana, IND · – · – · –")
    );
    // FIDE's search offers no Lichess name to look up.
    assert!(!app.shows("players-match-typed"));
    app.wait_for_view_preference(crate::prefs::ViewPreference::PlayersFide(Some(true)));
}

/// A FIDE result picked from the list opens the player's FIDE card; the way back to the
/// leaderboard closes it.
#[gpui_kit::test]
fn a_fide_result_opens_the_players_card(cx: &mut gpui_kit::TestAppContext) {
    let mut app = searching(cx);
    app.click(("players-match", 0usize));
    wait_for_card(&mut app);
    app.click("players-back");
    app.wait_gone("players-fide-card");
    app.find(("players-board-row", 0usize));
}

/// Enter in the FIDE search opens the first player found.
#[gpui_kit::test]
fn enter_opens_the_first_fide_player_found(cx: &mut gpui_kit::TestAppContext) {
    let mut app = searching(cx);
    app.find(("players-match", 0usize));
    app.press("enter");
    wait_for_card(&mut app);
}

/// A lichess.org/fide link opens the player's FIDE card on Players, the search switched to FIDE.
#[gpui_kit::test]
fn a_fide_link_opens_the_players_card(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.online();
    app.with_window(|window, cx| {
        let link = format!("https://lichess.org/fide/{FIDE_PLAYER}/Erigaisi_Arjun");
        let command = crate::links::pasted(&link)
            .into_iter()
            .next()
            .expect("the link opens something");
        (command.run)(window, cx);
    });
    app.wait_for_page(Page::Players);
    wait_for_card(&mut app);
}

/// Another page opens a FIDE player by id (a broadcast's player) through the hook the app sets,
/// over a Lichess player open before.
#[gpui_kit::test]
fn a_fide_id_from_another_page_opens_the_card(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.online();
    app.open("Players");
    app.cx.update(|cx| {
        let page =
            crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("the Players page");
        page.update(cx, |page, cx| {
            page.show_profile(
                kchess_contracts::types::LichessUser {
                    username: "Rival".into(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    app.open("Watch");
    app.with_window(|window, cx| {
        kchess_ui_board::player_search::open_fide_player(FIDE_PLAYER, window, cx)
    });
    app.wait_for_page(Page::Players);
    wait_for_card(&mut app);
    let lichess_open = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::players::PlayersPage>(cx)
            .is_some_and(|page| page.read(cx).username().is_some())
    });
    assert!(!lichess_open, "the FIDE card replaces the Lichess player");
}
