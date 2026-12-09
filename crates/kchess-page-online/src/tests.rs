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

fn lost(kind: &str) -> OnlineConnection {
    serde_json::from_value(json!({
        "session": 5, "account": ME, "gameId": GAME, "lane": "game", "phase": "disconnected",
        "kind": kind, "message": "Lichess won't open this game here",
    }))
    .expect("a connection report")
}

