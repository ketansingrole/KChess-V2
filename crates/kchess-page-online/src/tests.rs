//! Play on Lichess over a scripted core, in a shell holding only it: the form and what it asks
//! Lichess for, the challenges, game link, games in progress and bots beside it, and the live
//! game's buttons, offers, Quick Pick actions, a correspondence move held for Confirm and a lost
//! connection.

use gpui_kit::component::WindowExt as _;
use gpui_kit::{px, size};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, ChallengeInfo, GameLinks, OngoingGame, OnlineBot, OnlineConnection,
    PresenceReport, Reply, StartResult, UsageReport,
};
use kchess_contracts::{CoreEvent, ErrorKind};
use kchess_domain::online_game::server::ServerEvent;
use kchess_ui_app::core::{AppCore, ClientEvent};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use serde_json::{Value, json};

use crate::OnlinePage;
use crate::game::LiveAction;
use crate::state::Phase;

/// The account signed in, which plays.
const ME: &str = "alice";
/// The game played on the board.
const GAME: &str = "Game1234";

fn data(accounts: &[&str]) -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts: accounts
            .iter()
            .map(|username| Account {
                username: (*username).into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    }
}

fn bot(username: &str) -> OnlineBot {
    OnlineBot {
        username: username.into(),
        title: Some("BOT".into()),
        blitz: Some(1500),
        rapid: Some(1600),
        classical: None,
    }
}

/// The page as its tests drive it.
type Page = PageWindow<OnlinePage>;

/// Play on Lichess in a window of its own over a scripted core holding `accounts`, connected:
/// no game in progress, nothing listed, and every write taken; `more` scripts more before the
/// live game starts. The page is shown as the sidebar shows it.
fn open(cx: &mut gpui_kit::TestAppContext, accounts: &[&str], more: impl FnOnce(&Script)) -> Page {
    let (mut app, script) = Started::scripted_bare(cx);
    script
        .answer::<calls::LoadData>(data(accounts))
        .answer::<calls::Usage>(UsageReport::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::Challenges>(Vec::new())
        .answer::<calls::JoinedTournaments>(Vec::new())
        .answer::<calls::StayConnected>(())
        .answer::<calls::OngoingGames>(Vec::new())
        .answer::<calls::OnlineChat>(Vec::new())
        .answer::<calls::OnlineBots>(Vec::new())
        .answer::<calls::StartOnline>(StartResult::default())
        .answer::<calls::CancelOnline>(())
        .answer::<calls::PlayOnline>(())
        .answer::<calls::OnlineAction>(())
        .answer::<calls::SendChat>(())
        .answer::<calls::OpenGame>(())
        .answer::<calls::AcceptChallenge>(())
        .answer::<calls::DeclineChallenge>(())
        .answer::<calls::CancelChallenge>(())
        .on::<calls::Presence>(|_| {
            Ok(PresenceReport {
                users: Default::default(),
                latency_ms: 40,
            })
        });
    more(&script);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    app.with_window(|_, cx| crate::state::init(cx));
    app.cx().run_until_parked();
    // The core reports its check for a game over, as it does once it answered.
    let idle: OnlineConnection = serde_json::from_value(json!({
        "session": 1, "account": ME, "gameId": "", "lane": "game", "phase": "idle",
    }))
    .expect("a connection report");
    app.with_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::OnlineState(idle)))
        });
    });
    app.cx().run_until_parked();
    let mut page = PageWindow::open(app, script, size(px(1280.), px(1000.)), OnlinePage::new);
    page.show();
    page
}

/// The core sends `event`, as its connection delivers one.
fn emit(page: &mut Page, event: CoreEvent) {
    page.in_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
    });
}

/// Lichess's stream brings `event`.
fn stream(page: &mut Page, event: Value) {
    emit(page, CoreEvent::OnlineEvent(ServerEvent::read(&event)));
}

/// The only argument of each call to `C`.
fn sent<C: kchess_contracts::calls::CoreCall>(script: &Script) -> Vec<Value> {
    script
        .calls::<C>()
        .into_iter()
        .map(|args| args.into_iter().next().unwrap_or(Value::Null))
        .collect()
}

/// The live game's state, read.
fn online<R>(page: &mut Page, read: impl FnOnce(&crate::state::OnlineState) -> R) -> R {
    page.app
        .with_window(|_, cx| read(crate::state::handle(cx).read(cx)))
}

/// A game against Bob starts, alice White, sent whole with `moves` played: real time at 5+3,
/// or correspondence at three days a move.
fn start_game(page: &mut Page, moves: &str, correspondence: bool) {
    let speed = if correspondence {
        "correspondence"
    } else {
        "blitz"
    };
    stream(
        page,
        json!({ "type": "gameStart", "game": {
            "gameId": GAME, "speed": speed, "color": "white", "rated": false,
            "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
        } }),
    );
    let mut full = json!({ "type": "gameFull", "id": GAME, "rated": false, "speed": speed,
        "variant": { "key": "standard" }, "initialFen": "startpos",
        "white": { "id": ME, "name": ME, "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1600 },
        "state": { "type": "gameState", "moves": moves, "wtime": 300_000, "btime": 300_000,
            "status": "started" } });
    if correspondence {
        full["daysPerTurn"] = json!(3);
    } else {
        full["clock"] = json!({ "initial": 300_000, "increment": 3000 });
    }
    stream(page, full);
}

/// The game's stream: `moves` played, and `more` (offers, a result) beside them.
fn state(page: &mut Page, moves: &str, more: Value) {
    let mut state = json!({ "type": "gameState", "id": GAME, "moves": moves,
        "wtime": 290_000, "btime": 290_000, "status": "started" });
    for (key, value) in more.as_object().expect("fields") {
        state[key] = value.clone();
    }
    stream(page, state);
}

fn challenge(id: &str, direction: &str) -> ChallengeInfo {
    serde_json::from_value(json!({
        "id": id, "account": ME, "direction": direction,
        "opponent": { "name": "Bob", "rating": 1650, "provisional": true },
        "variant": "standard", "variantName": "Standard", "rated": true, "speed": "blitz",
        "timeControl": { "type": "clock", "limit": 300, "increment": 3 }, "color": "white",
        "playable": true, "receivedAt": 0,
    }))
    .expect("a challenge")
}

fn ongoing(id: &str, playable: bool) -> OngoingGame {
    serde_json::from_value(json!({
        "gameId": id, "account": ME, "opponent": { "name": "Bob", "rating": 1700 },
        "color": "white",
        "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        "lastMove": "e2e4", "isMyTurn": true, "secondsLeft": 90_000, "variant": "standard",
        "speed": "correspondence", "rated": false, "playable": playable,
    }))
    .expect("an ongoing game")
}

/// The summary names the game the form starts.
#[test]
fn the_summary_names_the_game() {
    use crate::state::Form;
    use kchess_domain::variant::Variant;
    let mut form = Form::default();
    assert_eq!(
        crate::summary(&form, Some("Standard")),
        "15+10 · Rapid · Casual"
    );
    form.correspondence = true;
    form.rated = true;
    form.days = 1.;
    form.variant = Variant::Atomic;
    assert_eq!(
        crate::summary(&form, Some("Atomic")),
        "Atomic · 1 day per move · Rated"
    );
    let computer = Form {
        computer: true,
        level: 4,
        rated: true,
        ..Form::default()
    };
    assert_eq!(
        crate::summary(&computer, Some("Standard")),
        "Lichess AI level 4 · 15+10 · Rapid · Casual"
    );
}

/// Without an account the page asks to connect one, and offers the computer instead.
#[gpui_kit::test]
fn without_an_account_the_computer_is_offered(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], |_| {});
    assert!(!page.shows("online-start"));
    page.click("online-computer");
    assert_eq!(page.opened(), ["Computer"]);
}

/// The form's clock, kind of game and side are what Start asks Lichess for; the seek shows
/// with Cancel, which tells Lichess and brings the form back.
#[gpui_kit::test]
fn the_form_starts_the_game_it_shows(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| online.form.minutes = 30.)
    });
    page.click(("online-increment", 0usize));
    page.click(("online-color", 2usize));
    page.click(("online-rated", 1usize));
    assert_eq!(page.label("online-start").as_deref(), Some("Find opponent"));
    page.click("online-start");
    let options = &sent::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["minutes"], &options["increment"]),
        (&json!(30), &json!(0))
    );
    assert_eq!(
        (&options["color"], &options["rated"]),
        (&json!("black"), &json!(true))
    );
    assert!(page.shows("online-cancel"));
    assert!(!page.shows("online-start"));
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [LiveAction::CancelSeek]
    );
    page.click("online-cancel");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);
    assert!(page.shows("online-start"));
}

/// Lichess AI takes the place of the opponent, at the level picked, and correspondence asks
/// for days a move; Start says what it will do.
#[gpui_kit::test]
fn the_form_plays_the_computer_by_correspondence(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.click(("online-opponent", 1usize));
    page.click(("online-level", 6usize));
    page.click(("online-mode", 1usize));
    page.click(("online-days", 0usize));
    assert_eq!(
        page.label("online-start").as_deref(),
        Some("Play Lichess AI")
    );
    page.click("online-start");
    let options = &sent::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["aiLevel"], &options["days"], &options["rated"]),
        (&json!(7), &json!(1), &json!(false))
    );
}

/// A clock Lichess blocks for a seek keeps Start off; a public correspondence seek is offered.
#[gpui_kit::test]
fn a_clock_lichess_blocks_keeps_start_off(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| online.form.minutes = 3.)
    });
    page.click(("online-increment", 0usize));
    assert!(!page.enabled("online-start"), "3+0 is no seek on Lichess");
    page.click(("online-mode", 1usize));
    assert!(page.enabled("online-start"));
    assert_eq!(page.label("online-start").as_deref(), Some("Create seek"));
}

/// A challenge to the account is accepted from its row, which opens the game's page; another
/// is declined with the reason picked.
#[gpui_kit::test]
fn a_challenge_is_accepted_or_declined_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    emit(
        &mut page,
        CoreEvent::ChallengesUpdate(vec![
            challenge("Chal0001", "in"),
            challenge("Chal0002", "in"),
        ]),
    );
    page.click(("challenge-accept", 0usize));
    assert_eq!(
        sent::<calls::AcceptChallenge>(&page.script),
        [json!("Chal0001")]
    );
    assert_eq!(page.opened(), ["Online"]);
    page.click(("challenge-decline", 1usize));
    page.click_label("Too fast for me");
    assert_eq!(
        page.script.calls::<calls::DeclineChallenge>(),
        [vec![json!("Chal0002"), json!("tooFast")]]
    );
}

/// A challenge the account sent is withdrawn from its row.
#[gpui_kit::test]
fn a_sent_challenge_is_withdrawn_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME, "carol"], |_| {});
    emit(
        &mut page,
        CoreEvent::ChallengesUpdate(vec![challenge("Chal0003", "out")]),
    );
    page.click(("challenge-withdraw", 0usize));
    assert_eq!(
        sent::<calls::CancelChallenge>(&page.script),
        [json!("Chal0003")]
    );
}

/// A game link is made from the form's game and shows its three links; withdrawn, its button
/// comes back. A login Lichess refuses asks to connect the account again.
#[gpui_kit::test]
fn a_game_link_is_made_and_withdrawn(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |script| {
        script
            .answer::<calls::CreateGameLink>(Reply::Done(GameLinks {
                id: "Link0001".into(),
                url: "https://lichess.org/Link0001".into(),
                url_white: "https://lichess.org/Link0001?color=white".into(),
                url_black: "https://lichess.org/Link0001?color=black".into(),
            }))
            .answer::<calls::CancelGameLink>(Reply::Done(true));
    });
    page.click("online-game-link");
    let options = &sent::<calls::CreateGameLink>(&page.script)[0];
    assert_eq!(
        (&options["minutes"], &options["account"]),
        (&json!(15), &json!(ME))
    );
    assert!(page.shows(("online-link-copy", 2usize)));
    page.click("online-link-cancel");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    page.in_window(|window, cx| window.close_all_dialogs(cx));
    page.on_page(|page, _, cx| page.cancel_game_link(cx));
    assert_eq!(
        page.script.calls::<calls::CancelGameLink>(),
        [vec![json!(ME), json!("Link0001")]]
    );
    assert!(page.shows("online-game-link"));
    page.script
        .answer::<calls::CreateGameLink>(Reply::NeedsReconnect);
    page.click("online-game-link");
    assert!(page.shows("online-link-reconnect"));
}

/// The bots online are read as the page shows, the first few listed until all are asked for;
/// one is challenged with the form's game. A failed read is tried again from its line.
#[gpui_kit::test]
fn the_bots_online_are_challenged(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |script| {
        script.answer::<calls::OnlineBots>((0..10).map(|n| bot(&format!("bot{n}"))).collect());
    });
    assert!(page.shows(("online-bot-challenge", 7usize)));
    assert!(!page.shows(("online-bot-challenge", 9usize)));
    page.click("online-bots-all");
    assert!(page.shows(("online-bot-challenge", 9usize)));
    page.script
        .fail::<calls::OnlineBots>("Lichess did not answer");
    page.on_page(|page, _, cx| page.load_bots(cx));
    let asked = page.script.count::<calls::OnlineBots>();
    page.script.answer::<calls::OnlineBots>(vec![bot("maia1")]);
    page.click("online-bots-retry");
    assert_eq!(page.script.count::<calls::OnlineBots>(), asked + 1);
    page.click(("online-bot-challenge", 0usize));
    let options = &sent::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["target"], &options["color"]),
        (&json!("maia1"), &json!("random"))
    );
}

/// A game in progress opens on the board from its row; one Lichess keeps from apps is
/// watched instead, and the list is read again on asking.
#[gpui_kit::test]
fn a_game_in_progress_opens_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |script| {
        script.answer::<calls::OngoingGames>(vec![
            ongoing("Post0001", true),
            ongoing("Else0001", false),
        ]);
    });
    assert_eq!(
        page.label(("ongoing-play", 0usize)).as_deref(),
        Some("Play")
    );
    assert_eq!(
        page.label(("ongoing-play", 1usize)).as_deref(),
        Some("Watch")
    );
    let reads = page.script.count::<calls::OngoingGames>();
    page.click("ongoing-refresh");
    assert_eq!(page.script.count::<calls::OngoingGames>(), reads + 1);
    page.click(("ongoing-play", 1usize));
    assert_eq!(page.script.count::<calls::OpenGame>(), 0);
    page.click(("ongoing-play", 0usize));
    assert_eq!(
        page.script.calls::<calls::OpenGame>(),
        [vec![json!(ME), json!("Post0001")]]
    );
    assert_eq!(page.opened(), ["Watch:WatchGame(\"Else0001\")", "Online"]);
}

/// A game before each side has moved is aborted, not resigned; once under way, a draw is
/// offered from its button and resigning asks first.
#[gpui_kit::test]
fn a_live_games_buttons_act_on_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "", false);
    assert!(page.shows("online-abort"));
    assert!(!page.enabled("online-draw"));
    page.click("online-abort");
    assert_eq!(
        page.script.calls::<calls::OnlineAction>(),
        [vec![json!(GAME), json!("abort")]]
    );
    state(&mut page, "e2e4 e7e5", json!({}));
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [
            LiveAction::Takeback,
            LiveAction::OfferDraw,
            LiveAction::AddTime,
            LiveAction::Resign,
            LiveAction::Flip,
        ]
    );
    page.click("online-draw");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(
        sent::<calls::OnlineAction>(&page.script).len(),
        1,
        "nothing is offered before it is confirmed"
    );
    page.press("enter");
    page.wait(std::time::Duration::from_secs(1));
    assert_eq!(
        sent::<calls::OnlineAction>(&page.script).len(),
        2,
        "the draw is offered"
    );
    page.click("online-resign");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(
        page.script.count::<calls::OnlineAction>(),
        2,
        "nothing resigns before it is confirmed"
    );
}

/// The opponent's draw offer is answered from its notice, as is their takeback request.
#[gpui_kit::test]
fn the_opponents_offers_are_answered(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    state(
        &mut page,
        "e2e4 e7e5",
        json!({ "bdraw": true, "btakeback": true }),
    );
    page.click("draw-decline");
    page.click("takeback-accept");
    let actions: Vec<Value> = page
        .script
        .calls::<calls::OnlineAction>()
        .into_iter()
        .map(|args| args[1].clone())
        .collect();
    assert_eq!(actions, [json!("declineDraw"), json!("takeback")]);
}

/// Quick Pick's actions are the game's buttons: Flip turns the board, and one the game no
/// longer allows does nothing.
#[gpui_kit::test]
fn quick_picks_actions_follow_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    assert!(page.read_with(|page, cx| page.actions(cx)).is_empty());
    start_game(&mut page, "e2e4 e7e5", false);
    let act = |page: &mut Page, action: LiveAction| {
        let view = page.page.clone();
        page.in_window(move |window, cx| OnlinePage::act(&view, action, window, cx));
    };
    act(&mut page, LiveAction::Flip);
    assert!(online(&mut page, |online| online.flipped));
    act(&mut page, LiveAction::OfferDraw);
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(page.script.count::<calls::OnlineAction>(), 0);
    page.press("enter");
    page.wait(std::time::Duration::from_secs(1));
    act(&mut page, LiveAction::Rematch);
    assert_eq!(page.script.count::<calls::OnlineAction>(), 1);
    assert_eq!(
        page.script.count::<calls::StartOnline>(),
        0,
        "no rematch mid-game"
    );
    act(&mut page, LiveAction::Resign);
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(page.script.count::<calls::OnlineAction>(), 1);
}

/// A finished game offers its rematch and New game; the opponent's rematch offer is accepted
/// from its notice.
#[gpui_kit::test]
fn a_finished_game_offers_a_rematch(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "", false);
    state(
        &mut page,
        "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7",
        json!({ "status": "mate", "winner": "white" }),
    );
    assert_eq!(online(&mut page, |online| online.phase), Phase::Finished);
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [
            LiveAction::Rematch,
            LiveAction::NewOpponent,
            LiveAction::Analyse,
            LiveAction::NewGame,
            LiveAction::Flip,
            LiveAction::CopyPgn,
        ]
    );
    let mut offer = challenge("Rema0001", "in");
    offer.rematch_of = Some(GAME.into());
    emit(&mut page, CoreEvent::ChallengesUpdate(vec![offer]));
    page.click("rematch-accept");
    assert_eq!(
        sent::<calls::AcceptChallenge>(&page.script),
        [json!("Rema0001")]
    );
    page.click("online-rematch");
    let rematch = &sent::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&rematch["target"], &rematch["color"]),
        (&json!("bob"), &json!("black"))
    );
}

/// Leaving a finished game for the form tells Lichess the page no longer follows it.
#[gpui_kit::test]
fn new_game_leaves_the_finished_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "", false);
    state(&mut page, "", json!({ "status": "aborted" }));
    page.click("online-new");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);
    assert_eq!(online(&mut page, |online| online.phase), Phase::Idle);
    assert!(page.shows("online-start"));
}

/// A correspondence move waits for Confirm, as one sent cannot be taken back; Cancel takes it
/// back off the board, and a move from Lichess drops it.
#[gpui_kit::test]
fn a_correspondence_move_waits_for_confirm(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "", true);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert!(page.read(|page| page.pending().is_some()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 0);
    page.click("move-cancel");
    assert!(page.read(|page| page.pending().is_none()));
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    page.click("move-confirm");
    assert_eq!(
        page.script.calls::<calls::PlayOnline>(),
        [vec![json!(GAME), json!("e2e4")]]
    );
    // A move held when Lichess brings one is dropped.
    state(&mut page, "e2e4 e7e5", json!({}));
    page.on_page(|page, _, cx| page.board_move("g1f3".into(), cx));
    state(&mut page, "e2e4 e7e5 g1f3", json!({}));
    assert!(page.read(|page| page.pending().is_none()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 1);
}

/// A real-time move is sent at once.
#[gpui_kit::test]
fn a_live_move_is_sent_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "", false);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert_eq!(
        page.script.calls::<calls::PlayOnline>(),
        [vec![json!(GAME), json!("e2e4")]]
    );
}

#[gpui_kit::test]
fn every_move_waits_for_confirm_once_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.on_page(|_, _, cx| {
        crate::settings::change(cx, |settings| settings.frontend.confirm_every_move = true)
    });
    start_game(&mut page, "", false);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert!(page.read(|page| page.pending().is_some()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 0);
    page.click("move-confirm");
    assert_eq!(page.script.count::<calls::PlayOnline>(), 1);
}

fn lost(kind: &str) -> OnlineConnection {
    serde_json::from_value(json!({
        "session": 5, "account": ME, "gameId": GAME, "lane": "game", "phase": "disconnected",
        "kind": kind, "message": "Lichess won't open this game here",
    }))
    .expect("a connection report")
}

/// A game Lichess refuses here is put to the player once, and offered to watch instead of
/// reconnecting; watching leaves it.
#[gpui_kit::test]
fn a_refused_game_is_offered_to_watch(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    emit(&mut page, CoreEvent::OnlineState(lost("refused")));
    assert_eq!(
        online(&mut page, |online| online.failure),
        Some(ErrorKind::Refused)
    );
    // Asked in the app's window, where the live game puts it.
    assert!(
        page.app
            .with_window(|window, cx| window.has_active_dialog(cx))
    );
    page.app
        .with_window(|window, cx| window.close_all_dialogs(cx));
    assert!(!page.shows("online-reconnect"));
    page.click("online-watch");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);
    // The game's start opened the page; watching follows the game's link.
    assert_eq!(page.opened(), ["Online", "Watch:WatchGame(\"Game1234\")"]);
}

/// A connection that may come back offers Reconnect, which asks Lichess for the game.
#[gpui_kit::test]
fn an_interrupted_game_offers_to_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    emit(&mut page, CoreEvent::OnlineState(lost("offline")));
    page.app
        .with_window(|window, cx| window.close_all_dialogs(cx));
    let asked = page.script.count::<calls::ResumeOnline>();
    page.click("online-reconnect");
    assert_eq!(page.script.count::<calls::ResumeOnline>(), asked + 1);
}

/// A link to a game opens it on the board, unless it is already the game played there.
#[gpui_kit::test]
fn a_link_to_a_game_opens_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.on_page(|page, window, cx| page.follow(Link::OnlineGame("Post0001".into()), window, cx));
    assert_eq!(
        page.script.calls::<calls::OpenGame>(),
        [vec![json!(ME), json!("Post0001")]]
    );
    start_game(&mut page, "", false);
    page.on_page(|page, window, cx| page.follow(Link::OnlineGame(GAME.into()), window, cx));
    assert_eq!(page.script.count::<calls::OpenGame>(), 1);
}

/// A player is challenged from another page with the form's game, at a clock Lichess allows
/// for a challenge; not while a game is on.
#[gpui_kit::test]
fn a_player_is_challenged_unless_a_game_is_on(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| {
            online.form.minutes = 1.;
            online.form.increment = 0.;
        })
    });
    page.on_page(|page, window, cx| page.follow(Link::ChallengePlayer("Bob".into()), window, cx));
    let options = &sent::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (
            &options["target"],
            &options["minutes"],
            &options["increment"]
        ),
        (&json!("Bob"), &json!(10), &json!(0))
    );
    // The challenge waits as a seek does: another is refused meanwhile.
    page.on_page(|page, window, cx| page.challenge_rated("Carol", true, window, cx));
    assert_eq!(page.script.count::<calls::StartOnline>(), 1);
    page.in_window(|window, cx| crate::play(5., 3., false, window, cx));
    assert_eq!(page.script.count::<calls::StartOnline>(), 1);
}

/// A challenge opened by its link joins the list; one Lichess will not show without a fresh
/// login asks to connect the account again.
#[gpui_kit::test]
fn a_challenge_opened_by_its_link_is_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ME], |script| {
        script.answer::<calls::ShowChallenge>(Reply::Done(challenge("Link0001", "in")));
    });
    page.on_page(|page, window, cx| page.follow(Link::Challenge("Link0001".into()), window, cx));
    assert_eq!(
        page.script.calls::<calls::ShowChallenge>(),
        [vec![json!(ME), json!("Link0001")]]
    );
    assert!(page.shows(("challenge-accept", 0usize)));
    page.script
        .answer::<calls::ShowChallenge>(Reply::NeedsReconnect);
    page.on_page(|page, window, cx| page.follow(Link::Challenge("Link0002".into()), window, cx));
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
}
