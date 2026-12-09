use super::{correspondence_started, describe_control};
use kchess_contracts::calls;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;

/// A board page's app with the live game of its own, over a scripted core: every answer is in
/// before the test reads the state, so nothing it checks depends on when a core thread ran.
fn started(cx: &mut gpui_kit::TestAppContext) -> (Started, Script) {
    let (mut app, script) = Started::scripted_bare(cx);
    app.with_window(|_, cx| super::init(cx));
    app.cx().run_until_parked();
    (app, script)
}

/// The core sends `event`, as its connection delivers one.
fn emit(app: &mut Started, event: kchess_contracts::events::CoreEvent) {
    app.with_window(|_, cx| {
        let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
        events.update(cx, |_, cx| {
            cx.emit(kchess_ui_app::core::ClientEvent::Event(event))
        });
    });
    app.cx().run_until_parked();
}

/// The core's report of the game lane with no game, in `session`.
fn idle(session: u64) -> kchess_domain::online_game::connection::OnlineConnection {
    serde_json::from_value(serde_json::json!({
        "session": session, "account": "me", "gameId": "", "lane": "game", "phase": "idle",
    }))
    .expect("a connection report")
}
use kchess_contracts::types::ChallengeTimeControl;
use serde_json::Number;

fn clock(limit: u64, increment: u64) -> ChallengeTimeControl {
    ChallengeTimeControl::Clock {
        limit: Number::from(limit),
        increment: Number::from(increment),
    }
}

/// The board's online state once the core reported its startup check over and lends help.
fn settled(app: &mut Started) -> gpui_kit::Entity<super::OnlineState> {
    emit(
        app,
        kchess_contracts::events::CoreEvent::OnlineState(idle(1)),
    );
    let online = app.with_window(|_, cx| super::handle(cx));
    assert!(
        app.with_window(|_, cx| online.read(cx).assistance_allowed()),
        "the startup check has ended"
    );
    online
}

/// A connection report in `phase`, for the state to hold.
fn connection(lane: &str, phase: &str) -> kchess_domain::online_game::connection::OnlineConnection {
    serde_json::from_value(serde_json::json!({
        "session": 1, "account": "me", "gameId": "", "lane": lane, "phase": phase,
    }))
    .expect("a connection report")
}

fn ongoing(id: &str, speed: &str, my_turn: bool) -> kchess_contracts::types::OngoingGame {
    serde_json::from_value(serde_json::json!({
        "gameId": id,
        "account": "alice",
        "opponent": { "name": "bob" },
        "fen": "8/8/8/8/8/8/8/8 w - - 0 1",
        "isMyTurn": my_turn,
        "variant": "standard",
        "speed": speed,
        "rated": false,
    }))
    .expect("an ongoing game")
}

/// The live game's handlers over a scripted core: what each asks Lichess, what each answer and
/// event does to the game, and the answers that come late or fail.
mod scripted {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use gpui_kit::Entity;
    use gpui_kit::component::WindowExt as _;
    use kchess_contracts::calls;
    use kchess_contracts::types::{
        Account, AppData, Assistance, ChallengeInfo, DeclineReason, JoinedTournament, Lane,
        LobbyState, OngoingGame, OnlineAction, OnlineConnection, OnlinePhase, PresenceReport,
        Resumed, StartResult, UsageReport, UserPresence,
    };
    use kchess_contracts::{ErrorKind, events::CoreEvent};
    use kchess_domain::online_game::model::Offer;
    use kchess_domain::online_game::server::ServerEvent;
    use kchess_ui_app::core::{AppCore, ClientEvent};
    use kchess_ui_app::scripted::Script;
    use kchess_ui_board::testing::Started;
    use serde_json::{Value, json};

    use super::super::{OnlineState, Phase};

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

    /// Everyone asked about online and playing, 40 ms away.
    fn presence(names: &[String]) -> PresenceReport {
        PresenceReport {
            users: names
                .iter()
                .map(|name| {
                    let status = UserPresence {
                        online: true,
                        playing: true,
                        signal: None,
                        playing_id: None,
                    };
                    (name.to_lowercase(), status)
                })
                .collect(),
            latency_ms: 40,
        }
    }

    /// The live game over a scripted core holding alice, connected: no game in progress, no
    /// challenges, tournaments or games in progress, and every write taken. The startup check has
    /// answered and every answer is in.
    fn open(cx: &mut gpui_kit::TestAppContext) -> (Started, Script, Entity<OnlineState>) {
        open_with(cx, |_| {})
    }

    /// `open`, with `more` scripted before the live game starts.
    fn open_with(
        cx: &mut gpui_kit::TestAppContext,
        more: impl FnOnce(&Script),
    ) -> (Started, Script, Entity<OnlineState>) {
        let (mut app, script) = Started::scripted_bare(cx);
        script
            .answer::<calls::LoadData>(data(&[ME]))
            .answer::<calls::Usage>(UsageReport::default())
            .answer::<calls::ChesscomAccounts>(Vec::new())
            .answer::<calls::Challenges>(Vec::new())
            .answer::<calls::JoinedTournaments>(Vec::new())
            .answer::<calls::StayConnected>(())
            .answer::<calls::OngoingGames>(Vec::new())
            .answer::<calls::OnlineChat>(Vec::new())
            .answer::<calls::StartOnline>(StartResult::default())
            .answer::<calls::CancelOnline>(())
            .answer::<calls::PlayOnline>(())
            .answer::<calls::OnlineAction>(())
            .answer::<calls::SendChat>(())
            .answer::<calls::OpenGame>(())
            .answer::<calls::AcceptChallenge>(())
            .answer::<calls::DeclineChallenge>(())
            .answer::<calls::CancelChallenge>(())
            .on::<calls::Presence>(|call| Ok(presence(&call.usernames.0)));
        more(&script);
        app.with_window(|_, cx| {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| super::super::init(cx));
        app.cx().run_until_parked();
        // The core reports its check for a game over, as it does once it answered.
        emit(&mut app, CoreEvent::OnlineState(idle(1)));
        let online = app.with_window(|_, cx| super::super::handle(cx));
        (app, script, online)
    }

    /// Work on the live game, then let what it started run.
    fn act<R>(
        app: &mut Started,
        online: &Entity<OnlineState>,
        work: impl FnOnce(&mut OnlineState, &mut gpui_kit::Context<OnlineState>) -> R,
    ) -> R {
        let result = app.with_window(|_, cx| online.update(cx, work));
        app.cx().run_until_parked();
        result
    }

    fn read<R>(
        app: &mut Started,
        online: &Entity<OnlineState>,
        read: impl FnOnce(&OnlineState) -> R,
    ) -> R {
        app.with_window(|_, cx| read(online.read(cx)))
    }

    /// The core sends `event`, as its connection delivers one.
    fn emit(app: &mut Started, event: CoreEvent) {
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
        });
        app.cx().run_until_parked();
    }

    /// Lichess's stream brings `event`.
    fn stream(app: &mut Started, event: Value) {
        emit(app, CoreEvent::OnlineEvent(ServerEvent::read(&event)));
    }

    /// The notices shown in the app's window.
    fn notices(app: &mut Started) -> usize {
        app.with_window(|window, cx| window.notifications(cx).len())
    }

    /// The only argument of each call to `C`.
    fn sent<C: kchess_contracts::calls::CoreCall>(script: &Script) -> Vec<Value> {
        script
            .calls::<C>()
            .into_iter()
            .map(|args| args.into_iter().next().unwrap_or(Value::Null))
            .collect()
    }

    /// A real-time 5+3 game against Bob starts, alice White, and its stream sends it whole with
    /// `moves` played.
    fn start_game(app: &mut Started, moves: &str) {
        stream(
            app,
            json!({ "type": "gameStart", "game": {
                "gameId": GAME, "speed": "blitz", "color": "white", "rated": true,
                "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
            } }),
        );
        stream(
            app,
            json!({ "type": "gameFull", "id": GAME, "rated": true, "speed": "blitz",
                "clock": { "initial": 300_000, "increment": 3000 },
                "variant": { "key": "standard" }, "initialFen": "startpos",
                "white": { "id": ME, "name": ME, "rating": 1500 },
                "black": { "id": "bob", "name": "Bob", "rating": 1600 },
                "state": { "type": "gameState", "moves": moves, "wtime": 300_000,
                    "btime": 300_000, "status": "started" } }),
        );
    }

    /// The game's stream says it is over: `winner` mated.
    fn mate(app: &mut Started, moves: &str, winner: &str) {
        stream(
            app,
            json!({ "type": "gameState", "id": GAME, "moves": moves, "wtime": 200_000,
                "btime": 200_000, "status": "mate", "winner": winner }),
        );
    }

    fn connection(session: u64, phase: &str, kind: Option<&str>) -> OnlineConnection {
        let mut report = json!({
            "session": session, "account": ME, "gameId": GAME, "lane": "game", "phase": phase,
        });
        if let Some(kind) = kind {
            report["kind"] = json!(kind);
        }
        serde_json::from_value(report).expect("a connection report")
    }

    /// The core's report of the game lane with no game, in `session`.
    fn idle(session: u64) -> OnlineConnection {
        serde_json::from_value(json!({
            "session": session, "account": ME, "gameId": "", "lane": "game", "phase": "idle",
        }))
        .expect("a connection report")
    }

    fn challenge(id: &str, direction: &str, control: Value) -> ChallengeInfo {
        serde_json::from_value(json!({
            "id": id, "account": ME, "direction": direction,
            "opponent": { "name": "Bob", "rating": 1650 },
            "variant": "standard", "variantName": "Standard", "rated": true, "speed": "blitz",
            "timeControl": control, "color": "white", "playable": true, "receivedAt": 0,
        }))
        .expect("a challenge")
    }

    fn live(id: &str, direction: &str) -> ChallengeInfo {
        challenge(
            id,
            direction,
            json!({ "type": "clock", "limit": 300, "increment": 3 }),
        )
    }

    fn by_post(id: &str) -> ChallengeInfo {
        challenge(id, "in", json!({ "type": "correspondence", "days": 3 }))
    }

    fn ongoing(id: &str, speed: &str, my_turn: bool) -> OngoingGame {
        serde_json::from_value(json!({
            "gameId": id, "account": ME, "opponent": { "name": "Bob" },
            "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
            "isMyTurn": my_turn, "variant": "standard", "speed": speed, "rated": false,
        }))
        .expect("an ongoing game")
    }

    thread_local! {
        /// What the app's alerts were asked to show, in order (`alerting`).
        static ALERTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    /// The app's alerts, recording what each was asked to show.
    fn alerting(app: &mut Started) {
        ALERTED.with(|alerted| alerted.borrow_mut().clear());
        app.with_window(|_, cx| {
            cx.set_global(crate::host::Alerts {
                desktop: |_, title, _, _| {
                    ALERTED.with(|alerted| alerted.borrow_mut().push(format!("desktop: {title}")))
                },
                your_move: |game, _| {
                    ALERTED.with(|alerted| {
                        alerted
                            .borrow_mut()
                            .push(format!("your move: {}", game.game_id))
                    })
                },
                challenge: |id, title, _, _| {
                    ALERTED.with(|alerted| {
                        alerted
                            .borrow_mut()
                            .push(format!("challenge {id}: {title}"))
                    })
                },
            })
        });
    }

    fn alerted() -> Vec<String> {
        ALERTED.with(|alerted| alerted.borrow().clone())
    }

    /// A move goes to Lichess once. When its answer is lost Lichess may have taken it: it is
    /// never sent again, and the game asks to reconnect to see where it stands.
    #[gpui_kit::test]
    fn a_lost_move_is_never_sent_again(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open_with(cx, |script| {
            script.fail::<calls::PlayOnline>("The connection dropped");
        });
        start_game(&mut app, "");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(
            script.calls::<calls::PlayOnline>(),
            [vec![json!(GAME), json!("e2e4")]]
        );
        let (phase, status) = read(&mut app, &online, |online| {
            (online.phase, online.model.online_status.clone())
        });
        assert_eq!(phase, Phase::Disconnected);
        assert!(status.contains("could not be confirmed"), "{status}");
        assert_eq!(notices(&mut app), before + 1);
        // Time passes, and nothing sends it again.
        app.cx()
            .executor()
            .advance_clock(std::time::Duration::from_secs(60));
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::PlayOnline>(), 1);
        // Reconnecting asks Lichess for the game, and follows it again.
        let resumed = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        script.answer::<calls::ResumeOnline>(Some(resumed));
        let asked = script.count::<calls::ResumeOnline>();
        act(&mut app, &online, |online, cx| online.reconnect(cx));
        assert_eq!(script.count::<calls::ResumeOnline>(), asked + 1);
        let (status, busy) = read(&mut app, &online, |online| {
            (online.model.online_status.clone(), online.busy)
        });
        assert_eq!((status.as_str(), busy), ("Reconnecting…", false));
        assert_eq!(script.count::<calls::PlayOnline>(), 1);
    }

    /// A move is not sent while nothing is played, nor while an earlier move is looked at.
    #[gpui_kit::test]
    fn no_move_is_sent_without_a_game(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(script.count::<calls::PlayOnline>(), 0);
        start_game(&mut app, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| online.view_ply(1, cx));
        assert_eq!(read(&mut app, &online, |online| online.ply()), 1);
        assert!(!read(&mut app, &online, crate::game::can_play));
        // Stepping past the last move follows the game again.
        act(&mut app, &online, |online, cx| online.view_ply(9, cx));
        assert_eq!(read(&mut app, &online, |online| online.view_ply), None);
        assert!(read(&mut app, &online, crate::game::can_play));
    }

    /// An action goes to Lichess for the game on the board and, once it answers, shows (a draw
    /// offered); one that fails says so and the game goes on.
    #[gpui_kit::test]
    fn an_action_goes_to_the_game_on_the_board(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::OfferDraw, cx)
        });
        assert_eq!(
            script.calls::<calls::OnlineAction>(),
            [vec![json!(GAME), json!("offerDraw")]]
        );
        assert_eq!(
            read(&mut app, &online, |online| online.model.draw_offer),
            Offer::Mine
        );
        script.fail::<calls::OnlineAction>("Lichess did not answer");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::Takeback, cx)
        });
        assert_eq!(notices(&mut app), before + 1);
        let (phase, takeback) = read(&mut app, &online, |online| {
            (online.phase, online.model.takeback_offer)
        });
        assert_eq!((phase, takeback), (Phase::Playing, Offer::None));
    }

    fn joined(account: &str, until: f64) -> JoinedTournament {
        serde_json::from_value(json!({
            "system": "arena", "id": "Arena001", "account": account, "name": "Hourly Blitz",
            "until": until,
        }))
        .expect("a tournament joined")
    }

}
