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

/// A correspondence game against Lichess's computer starts at once: it was once told as a seek
/// left open on Lichess for someone to join.
#[test]
fn a_correspondence_start_says_what_it_became() {
    assert!(correspondence_started(None, true).contains("against Lichess AI started"));
    assert!(correspondence_started(Some("Bob".into()), false).contains("sent to @Bob"));
    assert!(correspondence_started(None, false).contains("seek created"));
}

#[test]
fn controls_read_like_lichess() {
    assert_eq!(describe_control(&clock(300, 3)), "5+3");
    assert_eq!(describe_control(&clock(90, 0)), "1.5+0");
    let days = ChallengeTimeControl::Correspondence {
        days: Number::from(1),
    };
    assert_eq!(describe_control(&days), "1 day per move");
    assert_eq!(describe_control(&ChallengeTimeControl::Unlimited), "∞");
}

/// A resume is counted as it starts, so an answer to an earlier one is known for stale.
#[gpui_kit::test]
fn each_resume_is_counted_as_it_starts(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = started(cx);
    let online = app.with_window(|_, cx| super::handle(cx));
    let before = app.with_window(|_, cx| online.read(cx).resumes);
    app.with_window(|_, cx| super::resume_quietly(online.clone(), true, cx));
    app.with_window(|_, cx| super::resume(online.clone(), cx));
    assert_eq!(app.with_window(|_, cx| online.read(cx).resumes), before + 2);
}

/// A seek made after the core reported the check for a game in progress over, but before the
/// check answered, stays: the answer put the page back to its form while Lichess held the seek
/// (`e2e::live_game::a_seek_waits_for_the_check_for_a_game_in_progress`, found with
/// `KCHESS_TEST_JITTER=20`, `SEED=12227702194085158620`).
#[gpui_kit::test]
fn a_seek_made_as_the_check_ends_stays(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::events::CoreEvent;
    use kchess_domain::online_game::model::GamePhase;
    let (mut app, script) = started(cx);
    let online = settled(&mut app);
    let held = script.hold::<calls::ResumeOnline>();
    let before = app.with_window(|_, cx| online.read(cx).model.state_epoch);
    app.with_window(|_, cx| super::resume(online.clone(), cx));
    app.cx().run_until_parked();
    assert_eq!(held.held(), 1, "the check's answer is held");
    // The core reports this check over before it answers; the seek starts then.
    emit(&mut app, CoreEvent::OnlineState(idle(before as u64 + 1)));
    assert!(app.with_window(|_, cx| online.read(cx).model.state_epoch > before));
    app.with_window(|_, cx| {
        online.update(cx, |online, cx| {
            online.set_phase(GamePhase::Seeking, cx);
            // The check's answer alone puts the first wait back.
            online.recheck_after = std::time::Duration::from_secs(4 * 60);
        })
    });
    held.release();
    app.cx().run_until_parked();
    let (recheck, phase) = app.with_window(|_, cx| {
        let online = online.read(cx);
        (online.recheck_after, online.model.online_phase)
    });
    assert_eq!(recheck, super::RECHECK_FIRST, "the check has answered");
    assert_eq!(phase, GamePhase::Seeking);
}

/// A game being played redraws its clocks as they tick, and nothing else does. Over a scripted
/// core, every answer to the startup check is in before the redraws are counted: over a real one
/// they came from its threads whenever they came, and those that landed while the idle tick was
/// measured counted as its redraws (Stress on macOS, 2026-12-04 and 2026-12-05: 8 and 1).
#[gpui_kit::test]
fn a_game_being_played_redraws_as_its_clocks_tick(cx: &mut gpui_kit::TestAppContext) {
    use kchess_domain::online_game::model::GamePhase;
    let (mut app, _script) = Started::scripted_bare(cx);
    app.with_window(|_, cx| super::init(cx));
    app.cx().run_until_parked();
    let online = app.with_window(|_, cx| super::handle(cx));
    assert_eq!(
        app.with_window(|_, cx| online.read(cx).phase),
        super::Phase::Idle,
        "the startup check has answered"
    );
    let redraws = std::rc::Rc::new(std::cell::Cell::new(0));
    let _watch = app.with_window(|_, cx| {
        let redraws = redraws.clone();
        cx.observe(&online, move |_, _| redraws.set(redraws.get() + 1))
    });
    app.with_window(|_, cx| online.update(cx, |online, cx| online.tick(cx)));
    app.cx().run_until_parked();
    let idle = redraws.get();
    app.with_window(|_, cx| {
        online.update(cx, |online, cx| online.set_phase(GamePhase::Playing, cx))
    });
    app.cx().run_until_parked();
    let before = redraws.get();
    app.with_window(|_, cx| online.update(cx, |online, cx| online.tick(cx)));
    app.cx().run_until_parked();
    assert_eq!((idle, redraws.get()), (0, before + 1));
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

#[test]
fn each_pause_says_why() {
    use super::Pause;
    assert_eq!(
        Pause::Checking.text(),
        "Checking Lichess for a game in progress…"
    );
    assert_eq!(
        Pause::Unverified.text(),
        "Could not check Lichess for a game in progress"
    );
    assert_eq!(Pause::LiveGame.text(), "Paused during your Lichess game");
    assert_eq!(
        Pause::Arena.text(),
        "Paused while you're in a Lichess arena"
    );
}

/// Engine help needs both: no game of the account's on the board, and the core lending it. A
/// check that failed is told apart from a check under way and from a live game, which is
/// what decides whether Check again is offered.
#[gpui_kit::test]
fn engine_help_follows_both_the_board_and_the_core(cx: &mut gpui_kit::TestAppContext) {
    use super::{Pause, Phase};
    use kchess_contracts::types::Assistance;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let all = [
        Phase::Checking,
        Phase::Idle,
        Phase::Seeking,
        Phase::Playing,
        Phase::Finished,
        Phase::Disconnected,
    ];
    let lent = [
        Assistance::Allowed,
        Assistance::Unverified,
        Assistance::LiveGame,
        Assistance::Arena,
    ];
    let seen = app.with_window(|_, cx| {
        online.update(cx, |state, _| {
            let mut seen = Vec::new();
            for phase in all {
                for assistance in lent {
                    state.phase = phase;
                    state.assistance = assistance;
                    seen.push((phase, assistance, state.assistance_allowed(), state.pause()));
                }
            }
            // The core reporting its check of the game lane counts as checking, whatever the
            // board's phase.
            state.phase = Phase::Idle;
            state.assistance = Assistance::Unverified;
            state.model.online_connection = Some(connection("game", "checking"));
            let reported = state.pause();
            state.model.online_connection = Some(connection("events", "checking"));
            let other_lane = state.pause();
            state.model.online_connection = None;
            (seen, reported, other_lane)
        })
    });
    let (seen, reported, other_lane) = seen;
    let expected = |phase: Phase, assistance: Assistance| match (phase, assistance) {
        (Phase::Idle | Phase::Finished, Assistance::Allowed) => (true, None),
        (Phase::Checking, _) => (false, Some(Pause::Checking)),
        (Phase::Idle | Phase::Finished, Assistance::Unverified) => (false, Some(Pause::Unverified)),
        (Phase::Idle | Phase::Finished, Assistance::Arena) => (false, Some(Pause::Arena)),
        _ => (false, Some(Pause::LiveGame)),
    };
    for (phase, assistance, allowed, pause) in seen {
        assert_eq!(
            (allowed, pause),
            expected(phase, assistance),
            "{phase:?} with the core's {assistance:?}"
        );
    }
    assert_eq!(reported, Some(Pause::Checking));
    assert_eq!(other_lane, Some(Pause::Unverified));
}

/// Each change the core reports is taken and counted, so a status read asked before it is
/// known for stale; a read with nothing reported since sets the state to the core's.
#[gpui_kit::test]
fn the_cores_lock_is_followed(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::Assistance;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let (before, after, taken) = app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            let before = state.assistance_reports;
            state.receive(&CoreEvent::Assistance(Assistance::LiveGame), cx);
            (before, state.assistance_reports, state.assistance)
        })
    });
    assert_eq!((after, taken), (before + 1, Assistance::LiveGame));
    // The core still lends help (nothing changed there): reading it corrects the state.
    app.with_window(|_, cx| online.update(cx, |state, cx| state.read_assistance(cx)));
    app.cx().run_until_parked();
    assert_eq!(
        app.with_window(|_, cx| online.read(cx).assistance),
        Assistance::Allowed
    );
}

/// A failed check is tried again later, twice as late each time up to five minutes; not
/// while Lichess refuses the login, which connecting the account again checks itself.
#[gpui_kit::test]
fn a_failed_check_is_retried_later_each_time(cx: &mut gpui_kit::TestAppContext) {
    use std::time::Duration;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let waits = app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            state.recheck_after = super::RECHECK_FIRST;
            state._recheck = None;
            state.schedule_recheck(cx);
            let first = (state.recheck_after, state._recheck.is_some());
            state.recheck_after = Duration::from_secs(4 * 60);
            state.schedule_recheck(cx);
            let capped = state.recheck_after;
            state.recheck_after = super::RECHECK_FIRST;
            state.model.online_connection = Some(connection("events", "auth-required"));
            state.schedule_recheck(cx);
            let refused = (state.recheck_after, state._recheck.is_some());
            state.model.online_connection = None;
            (first, capped, refused)
        })
    });
    assert_eq!(
        waits,
        (
            (Duration::from_secs(30), true),
            Duration::from_secs(5 * 60),
            (Duration::from_secs(15), false),
        )
    );
}

/// Check again asks Lichess once more after a failed check, and only then.
#[gpui_kit::test]
fn check_again_follows_only_a_failed_check(cx: &mut gpui_kit::TestAppContext) {
    use super::Phase;
    use kchess_contracts::types::Assistance;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let asked = |app: &mut Started, assistance: Assistance| {
        app.with_window(|_, cx| {
            let before = online.update(cx, |state, _| {
                state.model.online_connection = None;
                state.phase = Phase::Idle;
                state.assistance = assistance;
                state.resumes
            });
            super::check_again(cx);
            let state = online.read(cx);
            (state.resumes - before, state.pause())
        })
    };
    assert_eq!(asked(&mut app, Assistance::Allowed), (0, None));
    assert_eq!(
        asked(&mut app, Assistance::Unverified),
        (1, Some(super::Pause::Checking))
    );
}

/// A retry that came due while the core was still checking was dropped, and with that check
/// failing too nothing asked again: engine help stayed locked (macOS CI, 2026-11-24,
/// `e2e::assistance::a_failed_check_is_retried_on_its_own`). It is made once that check fails.
#[gpui_kit::test]
fn a_retry_due_during_a_check_is_made_once_it_fails(cx: &mut gpui_kit::TestAppContext) {
    use super::{Pause, Phase};
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::Assistance;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let before = app.with_window(|_, cx| {
        online.update(cx, |state, _| {
            state.phase = Phase::Idle;
            state.assistance = Assistance::Unverified;
            state.model.online_connection = Some(connection("game", "checking"));
            state.resumes
        })
    });
    // The retry timer fires while the core's check is underway.
    let during = app.with_window(|_, cx| {
        super::check_again(cx);
        let state = online.read(cx);
        (state.resumes - before, state.pause())
    });
    assert_eq!(during, (0, Some(Pause::Checking)));
    // That check fails as well.
    app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            let failed = CoreEvent::OnlineState(connection("game", "disconnected"));
            state.receive(&failed, cx);
        })
    });
    app.cx().run_until_parked();
    let after = app.with_window(|_, cx| online.read(cx).resumes - before);
    assert_eq!(after, 1, "the retry is made once the check has failed");
}

/// Signing out while the games in progress loaded kept that request current: its answer
/// brought the account's games back, and an earlier failure stayed on the empty list.
#[gpui_kit::test]
fn games_in_progress_from_before_signing_out_do_not_come_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = started(cx);
    let (stale, error) = app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            online.ongoing_loading.show_error("Lichess did not answer");
            let asked = online.ongoing_loading.current();
            // No account is connected in a fresh profile.
            online.refresh_ongoing(cx);
            (
                online.ongoing_loading.is_current(asked),
                online.ongoing_loading.error().cloned(),
            )
        })
    });
    assert!(!stale);
    assert_eq!(error, None);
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

/// A correspondence game announces the player's move only when it just turned to them, in a
/// game not being played in the window: each other case stays quiet.
#[test]
fn only_a_correspondence_game_that_just_turned_to_you_is_your_move() {
    let game = ongoing("abc", "correspondence", true);
    assert!(super::is_your_move_now(&game, Some(false), "other"));
    // Not correspondence.
    assert!(!super::is_your_move_now(
        &ongoing("abc", "blitz", true),
        Some(false),
        "other"
    ));
    // Still the opponent's turn.
    assert!(!super::is_your_move_now(
        &ongoing("abc", "correspondence", false),
        Some(false),
        "other"
    ));
    // Already the player's move when last seen, or never seen.
    assert!(!super::is_your_move_now(&game, Some(true), "other"));
    assert!(!super::is_your_move_now(&game, None, "other"));
    // The game open in the window needs no announcement.
    assert!(!super::is_your_move_now(&game, Some(false), "abc"));
}

/// Asking for the games in progress with an account connected marks the list as read once the
/// current request's answer lands, failed or not.
#[gpui_kit::test]
fn the_current_answer_for_games_in_progress_lands(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = started(cx);
    settled(&mut app);
    script
        .answer::<calls::LoadData>(kchess_contracts::types::AppData {
            settings: kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core,
            accounts: vec![kchess_contracts::types::Account {
                username: "alice".into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            }],
            game_count: 0,
        })
        .fail::<calls::OngoingGames>("Lichess did not answer");
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            assert!(!online.ongoing_loaded);
            online.refresh_ongoing(cx);
        });
    });
    app.cx().run_until_parked();
    assert_eq!(script.count::<calls::OngoingGames>(), 1);
    assert!(app.with_window(|_, cx| super::handle(cx).read(cx).ongoing_loaded));
}

/// Starting a game asks the core at once: the state is busy until its answer comes.
#[gpui_kit::test]
fn starting_a_game_is_busy_until_the_core_answers(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = started(cx);
    settled(&mut app);
    script.fail::<calls::StartOnline>("Lichess did not answer");
    let busy = app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            online.start(None, cx);
            online.busy
        })
    });
    assert!(busy);
    app.cx().run_until_parked();
    assert_eq!(script.count::<calls::StartOnline>(), 1);
    assert!(!app.with_window(|_, cx| super::handle(cx).read(cx).busy));
}

/// Accepting a live challenge the core refuses leaves the
/// board on the game it was following, so that game's moves keep arriving.
#[gpui_kit::test]
fn a_refused_accept_leaves_the_board_on_its_game(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::ChallengeInfo;
    let (mut app, script) = started(cx);
    let online = settled(&mut app);
    script.fail::<calls::AcceptChallenge>("No account is connected");
    let challenge: ChallengeInfo = serde_json::from_value(serde_json::json!({
        "id": "Chal5678", "account": "other", "direction": "in", "opponent": { "name": "Bob" },
        "variant": "standard", "variantName": "Standard", "rated": false, "speed": "blitz",
        "timeControl": { "type": "clock", "limit": 300, "increment": 3 }, "color": "white",
        "playable": true, "receivedAt": 0,
    }))
    .expect("a challenge");
    let task = app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            state.model.online_account = "me".into();
            state.model.online_id = "Live1234".into();
            state.accept(&challenge, cx)
        })
    });
    let accepted = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = accepted.clone();
    app.cx()
        .spawn(async move |_| seen.set(Some(task.await)))
        .detach();
    app.cx().run_until_parked();
    let (account, id) = app.with_window(|_, cx| {
        let model = &online.read(cx).model;
        (model.online_account.clone(), model.online_id.clone())
    });
    assert_eq!(accepted.get(), Some(false));
    assert_eq!((account.as_str(), id.as_str()), ("me", "Live1234"));
}

/// Accepting a live challenge while a real-time game is on the board leaves the board on that
/// game until the core answers: moved to the challenge meanwhile, it dropped the game's moves.
#[gpui_kit::test]
fn an_accept_during_a_live_game_leaves_the_board_on_it(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::ChallengeInfo;
    use kchess_domain::online_game::model::GamePhase;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let challenge: ChallengeInfo = serde_json::from_value(serde_json::json!({
        "id": "Chal5678", "account": "other", "direction": "in", "opponent": { "name": "Bob" },
        "variant": "standard", "variantName": "Standard", "rated": false, "speed": "blitz",
        "timeControl": { "type": "clock", "limit": 300, "increment": 3 }, "color": "white",
        "playable": true, "receivedAt": 0,
    }))
    .expect("a challenge");
    let id = app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            state.model.online_account = "me".into();
            state.model.online_id = "Live1234".into();
            state.set_phase(GamePhase::Playing, cx);
            state.accept(&challenge, cx).detach();
            state.model.online_id.clone()
        })
    });
    assert_eq!(id, "Live1234");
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

    /// A seek asks Lichess for the game the form holds, as the active account, and shows the
    /// page busy until it answers; Cancel tells Lichess and puts the page back to its form.
    #[gpui_kit::test]
    fn a_seek_is_asked_for_and_cancelled(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let busy = app.with_window(|_, cx| {
            online.update(cx, |online, cx| {
                online.seek(5., 3., true, cx);
                online.busy
            })
        });
        assert!(busy, "busy until Lichess answers");
        app.cx().run_until_parked();
        let options = sent::<calls::StartOnline>(&script);
        assert_eq!(options.len(), 1);
        let options = &options[0];
        assert_eq!(
            (
                &options["minutes"],
                &options["increment"],
                &options["rated"]
            ),
            (&json!(5), &json!(3), &json!(true))
        );
        assert_eq!(
            (&options["color"], &options["account"]),
            (&json!("random"), &json!(ME))
        );
        assert_eq!(options.get("target"), None);
        let (phase, busy, status) = read(&mut app, &online, |online| {
            (
                online.phase,
                online.busy,
                online.model.online_status.clone(),
            )
        });
        assert_eq!((phase, busy), (Phase::Seeking, false));
        assert_eq!(status, "Looking for an opponent…");
        // Engine help stays off while a game is looked for.
        assert_eq!(
            read(&mut app, &online, |online| online.pause()),
            Some(super::super::Pause::LiveGame)
        );
        act(&mut app, &online, |online, cx| online.stop(cx));
        assert_eq!(script.count::<calls::CancelOnline>(), 1);
        assert_eq!(read(&mut app, &online, |online| online.phase), Phase::Idle);
    }

    /// A challenge sent to a player says it waits for them to accept.
    #[gpui_kit::test]
    fn a_challenge_waits_for_its_answer(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open_with(cx, |script| {
            script.answer::<calls::StartOnline>(StartResult {
                url: Some("https://lichess.org/AbCd1234".into()),
                ..StartResult::default()
            });
        });
        act(&mut app, &online, |online, cx| {
            online.form.target = "  Bob ".into();
            online.start(None, cx)
        });
        assert_eq!(
            sent::<calls::StartOnline>(&script)[0]["target"],
            json!("Bob")
        );
        assert_eq!(
            read(&mut app, &online, |online| online
                .model
                .online_status
                .clone()),
            "Challenge sent. Waiting for acceptance…"
        );
    }

    /// A seek Lichess refuses puts the page back to its form and says why.
    #[gpui_kit::test]
    fn a_refused_seek_goes_back_to_the_form(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open_with(cx, |script| {
            script.fail::<calls::StartOnline>("Lichess refused the seek");
        });
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.seek(10., 0., false, cx)
        });
        let (phase, busy) = read(&mut app, &online, |online| (online.phase, online.busy));
        assert_eq!((phase, busy), (Phase::Idle, false));
        assert_eq!(notices(&mut app), before + 1);
    }

    /// A game the core would refuse (a clock over three hours) is never asked for: it says why
    /// instead. Told while the window was being updated (Start's click), the notice was dropped,
    /// and Start seemed to do nothing.
    #[gpui_kit::test]
    fn a_game_the_core_would_refuse_is_not_asked_for(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.form.minutes = 200.;
            online.start(None, cx)
        });
        assert_eq!(script.count::<calls::StartOnline>(), 0);
        assert_eq!(notices(&mut app), before + 1);
        assert_eq!(read(&mut app, &online, |online| online.phase), Phase::Idle);
    }

    /// A correspondence game against Lichess's computer is casual, at the level picked, and
    /// says it started; the page stays on its form, as nothing is looked for.
    #[gpui_kit::test]
    fn a_correspondence_game_against_the_computer_is_casual(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.form.correspondence = true;
            online.form.computer = true;
            online.form.level = 5;
            online.form.rated = true;
            online.form.target = "Bob".into();
            online.start(None, cx)
        });
        let options = &sent::<calls::StartOnline>(&script)[0];
        assert_eq!(
            (&options["aiLevel"], &options["rated"]),
            (&json!(5), &json!(false))
        );
        assert_eq!((&options["days"], options.get("target")), (&json!(3), None));
        assert_eq!(read(&mut app, &online, |online| online.phase), Phase::Idle);
        assert_eq!(notices(&mut app), before + 1, "it says the game started");
    }

    /// A game that starts is played on the board: its chat and both players' connections are
    /// read, and engine help stays off until it ends, though the core lends it.
    #[gpui_kit::test]
    fn a_game_holds_engine_help_back_until_it_ends(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let help = |app: &mut Started| {
            app.with_window(|_, cx| {
                kchess_ui_board::live_game::handle(cx)
                    .read(cx)
                    .assistance_allowed()
            })
        };
        assert!(help(&mut app), "no game: the core lends help");
        start_game(&mut app, "");
        let (phase, opponent, color) = read(&mut app, &online, |online| {
            (
                online.phase,
                online.model.online_opponent.clone(),
                online.color(),
            )
        });
        assert_eq!((phase, opponent.as_str()), (Phase::Playing, "Bob"));
        assert_eq!(color, shakmaty::Color::White);
        assert!(!help(&mut app), "no help during a live game");
        assert!(read(&mut app, &online, |online| online.live_game_on()));
        assert_eq!(sent::<calls::OnlineChat>(&script), [json!(GAME)]);
        let asked = sent::<calls::Presence>(&script);
        assert_eq!(asked, [json!([ME, "bob"])]);
        let latency = read(&mut app, &online, |online| online.latency.clone());
        assert_eq!(latency, [40.]);
        mate(&mut app, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7", "white");
        let (phase, status) = read(&mut app, &online, |online| {
            (online.phase, online.model.online_status.clone())
        });
        assert_eq!(
            (phase, status.as_str()),
            (Phase::Finished, "You won by checkmate")
        );
        assert!(help(&mut app), "help is back once the game is over");
        // The presence is no longer read for a game over.
        assert!(read(&mut app, &online, |online| online.presence.is_none()));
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

    /// The opponent's draw offer and takeback request show as theirs, and a move answers the
    /// takeback request.
    #[gpui_kit::test]
    fn the_opponents_offers_show_until_answered(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        start_game(&mut app, "e2e4 e7e5");
        stream(
            &mut app,
            json!({ "type": "gameState", "id": GAME, "moves": "e2e4 e7e5", "wtime": 290_000,
                "btime": 290_000, "status": "started", "bdraw": true, "btakeback": true }),
        );
        let offers = read(&mut app, &online, |online| {
            (online.model.draw_offer, online.model.takeback_offer)
        });
        assert_eq!(offers, (Offer::Theirs, Offer::Theirs));
        stream(
            &mut app,
            json!({ "type": "gameState", "id": GAME, "moves": "e2e4 e7e5 g1f3",
                "wtime": 290_000, "btime": 290_000, "status": "started" }),
        );
        let offers = read(&mut app, &online, |online| {
            (
                online.model.draw_offer,
                online.model.takeback_offer,
                online.moves().len(),
            )
        });
        assert_eq!(offers, (Offer::None, Offer::None, 3));
    }

    /// A finished game's rematch challenges the same opponent to the same game, colours
    /// swapped; New opponent seeks that game against anyone and leaves the form as it was.
    #[gpui_kit::test]
    fn a_rematch_swaps_colours_and_a_new_opponent_seeks_the_same_game(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, "");
        mate(&mut app, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7", "white");
        act(&mut app, &online, |online, cx| online.rematch(cx));
        let rematch = &sent::<calls::StartOnline>(&script)[0];
        assert_eq!(
            (&rematch["target"], &rematch["color"], &rematch["rated"]),
            (&json!("bob"), &json!("black"), &json!(true))
        );
        assert_eq!(
            (&rematch["minutes"], &rematch["increment"]),
            (&json!(5), &json!(3))
        );
        // The rematch was sent: the page waits for it as for a seek, and it is cancelled.
        act(&mut app, &online, |online, cx| online.stop(cx));
        let form = read(&mut app, &online, |online| online.form.clone());
        act(&mut app, &online, |online, cx| online.new_opponent(cx));
        let seek = sent::<calls::StartOnline>(&script).pop().expect("a seek");
        assert_eq!(
            (seek.get("target"), &seek["color"]),
            (None, &json!("random"))
        );
        assert_eq!(
            (&seek["minutes"], &seek["rated"]),
            (&json!(5), &json!(true))
        );
        assert_eq!(read(&mut app, &online, |online| online.form.clone()), form);
    }

    /// A report from an older session of the core is stale and changes nothing; a game
    /// connection that failed for good keeps the kind of failure until it connects again.
    #[gpui_kit::test]
    fn reports_follow_the_latest_session(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        start_game(&mut app, "e2e4 e7e5");
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(5, "connected", None)),
        );
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(3, "disconnected", None)),
        );
        assert_eq!(
            read(&mut app, &online, |online| online.phase),
            Phase::Playing
        );
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(5, "disconnected", Some("refused"))),
        );
        let (phase, failure) = read(&mut app, &online, |online| (online.phase, online.failure));
        assert_eq!(
            (phase, failure),
            (Phase::Disconnected, Some(ErrorKind::Refused))
        );
        // The game is still the account's: it holds the connection, and help stays off.
        assert!(read(&mut app, &online, |online| online.busy_with_game()));
        assert!(read(&mut app, &online, |online| online.live_game_on()));
        // The event stream's own state never clears the game's failure.
        let mut events = connection(5, "connected", None);
        events.lane = Lane::Events;
        emit(&mut app, CoreEvent::OnlineState(events));
        assert_eq!(
            read(&mut app, &online, |online| online.failure),
            Some(ErrorKind::Refused)
        );
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(6, "connected", None)),
        );
        assert_eq!(read(&mut app, &online, |online| online.failure), None);
    }

    /// A game connection lost for good is put to the player once per loss, and again only
    /// after it came back and was lost once more.
    #[gpui_kit::test]
    fn a_lost_connection_is_asked_about_once(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        start_game(&mut app, "e2e4 e7e5");
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(5, "disconnected", None)),
        );
        let marked = |app: &mut Started| act(app, &online, |online, _| online.mark_alerted());
        assert!(marked(&mut app));
        assert!(!marked(&mut app), "one loss asks once");
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(5, "connected", None)),
        );
        assert!(!marked(&mut app), "nothing is lost");
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(6, "auth-required", None)),
        );
        assert!(marked(&mut app), "a new loss asks again");
    }

    /// The core restarting ends what the old one had: the game is checked for afresh and the
    /// new core's sessions, counted from the start, are followed.
    #[gpui_kit::test]
    fn a_restarted_core_is_asked_for_the_game_again(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, "e2e4 e7e5");
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(9, "connected", None)),
        );
        let (resumes, reads) = (
            script.count::<calls::ResumeOnline>(),
            script.count::<calls::AssistanceStatus>(),
        );
        let resumed = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        script.answer::<calls::ResumeOnline>(Some(resumed));
        let held = script.hold::<calls::ResumeOnline>();
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
        app.cx().run_until_parked();
        let epoch = read(&mut app, &online, |online| online.model.state_epoch);
        assert_eq!(epoch, 0.);
        assert_eq!(
            read(&mut app, &online, |online| online.pause()),
            Some(super::super::Pause::Checking)
        );
        drop(held);
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::ResumeOnline>(), resumes + 1);
        assert_eq!(script.count::<calls::AssistanceStatus>(), reads + 1);
        // The new core's first session is taken.
        emit(
            &mut app,
            CoreEvent::OnlineState(connection(1, "connected", None)),
        );
        let (id, connected) = read(&mut app, &online, |online| {
            let connection = online.model.online_connection.clone();
            (online.id().to_string(), connection.map(|c| c.phase))
        });
        assert_eq!(
            (id.as_str(), connected),
            (GAME, Some(OnlinePhase::Connected))
        );
    }

    /// An account connected closes the idle event stream before Lichess is asked for its game,
    /// and a game opened while that check is out waits for its answer, then opens: opened at
    /// once, the check cancelled it.
    #[gpui_kit::test]
    fn a_game_opened_during_the_check_opens_after_it(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let streams = script.count::<calls::StayConnected>();
        let held = script.hold::<calls::ResumeOnline>();
        app.with_window(|_, cx| super::super::account_connected(cx));
        app.cx().run_until_parked();
        assert_eq!(held.held(), 1, "the check is out");
        assert_eq!(
            sent::<calls::StayConnected>(&script)[streams..],
            [json!("")],
            "the idle stream closed first"
        );
        act(&mut app, &online, |online, cx| {
            online.open(ME, "Other123", cx)
        });
        assert_eq!(script.count::<calls::OpenGame>(), 0);
        drop(held);
        app.cx().run_until_parked();
        assert_eq!(
            script.calls::<calls::OpenGame>(),
            [vec![json!(ME), json!("Other123")]]
        );
        let (id, status) = read(&mut app, &online, |online| {
            (online.id().to_string(), online.model.online_status.clone())
        });
        assert_eq!(
            (id.as_str(), status.as_str()),
            ("Other123", "Opening game…")
        );
        // Then the event stream is the active account's again.
        assert_eq!(
            sent::<calls::StayConnected>(&script).last(),
            Some(&json!(ME))
        );
    }

    /// A challenge to one of the accounts joins the list once, however often it is told, and
    /// is alerted with who sent it; one the account sent is not.
    #[gpui_kit::test]
    fn a_challenge_received_joins_the_list_once(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        alerting(&mut app);
        let received = |app: &mut Started, challenge: ChallengeInfo| {
            emit(app, CoreEvent::ChallengeReceived(Box::new(challenge)));
        };
        received(&mut app, live("Chal0001", "in"));
        received(&mut app, live("Chal0001", "in"));
        received(&mut app, live("Chal0002", "out"));
        let ids = read(&mut app, &online, |online| {
            online
                .challenges
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(ids, ["Chal0001"]);
        assert_eq!(
            alerted(),
            [
                "challenge Chal0001: Bob (1650) challenges you",
                "challenge Chal0001: Bob (1650) challenges you",
            ]
        );
    }

    /// The challenges read before the core pushed a newer list are stale: the pushed list
    /// stands.
    #[gpui_kit::test]
    fn a_challenge_list_read_before_an_update_is_dropped(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        script.answer::<calls::Challenges>(vec![live("Chal0001", "in")]);
        let held = script.hold::<calls::Challenges>();
        act(&mut app, &online, |online, cx| online.load_challenges(cx));
        emit(
            &mut app,
            CoreEvent::ChallengesUpdate(vec![live("Chal0002", "in")]),
        );
        drop(held);
        app.cx().run_until_parked();
        let ids = read(&mut app, &online, |online| {
            online
                .challenges
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(ids, ["Chal0002"]);
        // A read with nothing pushed since is taken.
        act(&mut app, &online, |online, cx| online.load_challenges(cx));
        let ids = read(&mut app, &online, |online| {
            online
                .challenges
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(ids, ["Chal0001"]);
    }

    /// A challenge opened by its link stays first in the list until it is answered, though
    /// Lichess lists only the account's own; declined, it goes with Lichess's next list.
    #[gpui_kit::test]
    fn a_challenge_opened_by_its_link_stays_until_answered(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let opened = live("Link0001", "in");
        let ids = |app: &mut Started| {
            read(app, &online, |online| {
                online
                    .challenges
                    .iter()
                    .map(|c| c.id.clone())
                    .collect::<Vec<_>>()
            })
        };
        act(&mut app, &online, |online, _| {
            online.set_challenges(vec![live("Link0001", "in"), live("Chal0002", "in")]);
            online.open_challenge(opened.clone());
        });
        assert_eq!(ids(&mut app), ["Link0001", "Chal0002"]);
        emit(
            &mut app,
            CoreEvent::ChallengesUpdate(vec![live("Chal0002", "in")]),
        );
        assert_eq!(ids(&mut app), ["Link0001", "Chal0002"]);
        let busy = app.with_window(|_, cx| {
            online.update(cx, |online, cx| {
                online.decline(&opened, DeclineReason::TooFast, cx);
                online.busy_challenge.clone()
            })
        });
        assert_eq!(busy, "Link0001", "busy until Lichess answers");
        app.cx().run_until_parked();
        assert_eq!(
            script.calls::<calls::DeclineChallenge>(),
            [vec![json!("Link0001"), json!("tooFast")]]
        );
        assert_eq!(
            read(&mut app, &online, |online| online.busy_challenge.clone()),
            ""
        );
        emit(
            &mut app,
            CoreEvent::ChallengesUpdate(vec![live("Chal0002", "in")]),
        );
        assert_eq!(ids(&mut app), ["Chal0002"]);
    }

    /// Accepting a correspondence challenge says where its game went and reads the games in
    /// progress again; the board stays as it was.
    #[gpui_kit::test]
    fn an_accepted_correspondence_challenge_joins_the_games(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let (before, reads) = (notices(&mut app), script.count::<calls::OngoingGames>());
        let task = act(&mut app, &online, |online, cx| {
            online.accept(&by_post("Post0001"), cx)
        });
        let opened = app.cx().foreground_executor().block_test(task);
        assert!(!opened, "nothing opens on the board");
        assert_eq!(sent::<calls::AcceptChallenge>(&script), [json!("Post0001")]);
        assert_eq!(notices(&mut app), before + 1);
        assert_eq!(script.count::<calls::OngoingGames>(), reads + 1);
        assert_eq!(
            read(&mut app, &online, |online| online.id().to_string()),
            ""
        );
    }

    /// Accepting a live challenge moves the board to its game at once, so the game's first
    /// events are its own.
    #[gpui_kit::test]
    fn an_accepted_live_challenge_opens_on_the_board(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let reads = script.count::<calls::OngoingGames>();
        let task = app.with_window(|_, cx| {
            online.update(cx, |online, cx| online.accept(&live("Chal0001", "in"), cx))
        });
        let (account, id, status) = read(&mut app, &online, |online| {
            (
                online.account().to_string(),
                online.id().to_string(),
                online.model.online_status.clone(),
            )
        });
        assert_eq!((account.as_str(), id.as_str()), (ME, "Chal0001"));
        assert_eq!(status, "Starting the game…");
        app.cx().run_until_parked();
        assert!(app.cx().foreground_executor().block_test(task));
        assert_eq!(sent::<calls::AcceptChallenge>(&script), [json!("Chal0001")]);
        assert_eq!(
            script.count::<calls::OngoingGames>(),
            reads,
            "its game comes on the board"
        );
    }

    /// Withdrawing a challenge the account sent tells Lichess; a refusal says why and leaves
    /// the challenge listed, its button usable again.
    #[gpui_kit::test]
    fn a_sent_challenge_is_withdrawn(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open_with(cx, |script| {
            script.fail::<calls::CancelChallenge>("Lichess did not answer");
        });
        let sent_one = live("Chal0003", "out");
        act(&mut app, &online, |online, _| {
            online.set_challenges(vec![sent_one.clone()])
        });
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.withdraw(&sent_one, cx)
        });
        assert_eq!(sent::<calls::CancelChallenge>(&script), [json!("Chal0003")]);
        assert_eq!(notices(&mut app), before + 1);
        let (busy, listed) = read(&mut app, &online, |online| {
            (online.busy_challenge.clone(), online.challenges.len())
        });
        assert_eq!((busy.as_str(), listed), ("", 1));
    }

    /// The opponent's rematch offer is the challenge naming the game just finished.
    #[gpui_kit::test]
    fn a_rematch_offer_names_the_game_just_finished(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        start_game(&mut app, "");
        mate(&mut app, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7", "black");
        let mut offer = live("Rema0001", "in");
        offer.rematch_of = Some(GAME.into());
        let mut other = live("Chal0001", "in");
        other.rematch_of = Some("Older123".into());
        act(&mut app, &online, |online, _| {
            online.set_challenges(vec![other, offer]);
        });
        let found = read(&mut app, &online, |online| {
            online.rematch_offer().map(|c| c.id)
        });
        assert_eq!(found.as_deref(), Some("Rema0001"));
    }

    /// A correspondence game is announced as your move only when it turns to you, once; a game
    /// the core reports changed is read again.
    #[gpui_kit::test]
    fn a_correspondence_game_turning_to_you_is_announced_once(cx: &mut gpui_kit::TestAppContext) {
        let turn = Arc::new(Mutex::new(false));
        let mine = turn.clone();
        let (mut app, script, online) = open_with(cx, move |script| {
            script.on::<calls::OngoingGames>(move |_| {
                let mine = *mine.lock().expect("the turn");
                Ok(vec![
                    ongoing("Post0001", "correspondence", mine),
                    ongoing("Live0001", "blitz", mine),
                ])
            });
        });
        alerting(&mut app);
        let reads = script.count::<calls::OngoingGames>();
        *turn.lock().expect("the turn") = true;
        emit(&mut app, CoreEvent::OngoingChanged(()));
        assert_eq!(script.count::<calls::OngoingGames>(), reads + 1);
        assert_eq!(alerted(), ["your move: Post0001"]);
        emit(&mut app, CoreEvent::OngoingChanged(()));
        assert_eq!(alerted(), ["your move: Post0001"], "announced once");
        let (loaded, games) = read(&mut app, &online, |online| {
            (online.ongoing_loaded, online.ongoing.len())
        });
        assert_eq!((loaded, games), (true, 2));
    }

    /// Of two reads of the games in progress, only the later one's answer is taken, whichever
    /// comes first; a failure shows on the list.
    #[gpui_kit::test]
    fn only_the_latest_read_of_the_games_in_progress_counts(cx: &mut gpui_kit::TestAppContext) {
        let asked = Arc::new(Mutex::new(0));
        let counter = asked.clone();
        let (mut app, script, online) = open_with(cx, move |script| {
            script.on::<calls::OngoingGames>(move |_| {
                let mut asked = counter.lock().expect("the reads");
                *asked += 1;
                Ok((0..*asked)
                    .map(|n| ongoing(&format!("Game000{n}"), "blitz", false))
                    .collect())
            });
        });
        let held = script.hold::<calls::OngoingGames>();
        act(&mut app, &online, |online, cx| online.refresh_ongoing(cx));
        act(&mut app, &online, |online, cx| online.refresh_ongoing(cx));
        held.release_one(1);
        app.cx().run_until_parked();
        drop(held);
        app.cx().run_until_parked();
        assert_eq!(read(&mut app, &online, |online| online.ongoing.len()), 3);
        script.fail::<calls::OngoingGames>("Lichess did not answer");
        act(&mut app, &online, |online, cx| online.refresh_ongoing(cx));
        let (games, error) = read(&mut app, &online, |online| {
            (
                online.ongoing.len(),
                online.ongoing_loading.error().cloned(),
            )
        });
        assert_eq!(games, 3, "the games shown stay");
        assert!(error.is_some());
    }

    fn joined(account: &str, until: f64) -> JoinedTournament {
        serde_json::from_value(json!({
            "system": "arena", "id": "Arena001", "account": account, "name": "Hourly Blitz",
            "until": until,
        }))
        .expect("a tournament joined")
    }

    /// The event stream stays open for an account taking part in a tournament, else for the
    /// active one; a tournament over no longer counts.
    #[gpui_kit::test]
    fn the_event_stream_follows_a_tournament_first(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let later = kchess_games::now_ms() as f64 + 3_600_000.;
        script.answer::<calls::JoinedTournaments>(vec![joined("carol", later)]);
        act(&mut app, &online, |online, cx| online.stay_connected(cx));
        assert_eq!(
            sent::<calls::StayConnected>(&script).last(),
            Some(&json!("carol"))
        );
        script.answer::<calls::JoinedTournaments>(vec![joined("carol", 1.)]);
        act(&mut app, &online, |online, cx| online.stay_connected(cx));
        assert_eq!(
            sent::<calls::StayConnected>(&script).last(),
            Some(&json!(ME))
        );
    }

    /// Of two quick choices of the account to listen for, only the later names it, whichever
    /// read of the tournaments answers first; unknown tournaments leave the stream alone.
    #[gpui_kit::test]
    fn the_latest_choice_of_stream_wins(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let streams = script.count::<calls::StayConnected>();
        let held = script.hold::<calls::JoinedTournaments>();
        act(&mut app, &online, |online, cx| online.stay_connected(cx));
        act(&mut app, &online, |online, cx| online.stay_connected(cx));
        held.release_one(1);
        app.cx().run_until_parked();
        drop(held);
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::StayConnected>(), streams + 1);
        script.fail::<calls::JoinedTournaments>("Lichess did not answer");
        act(&mut app, &online, |online, cx| online.stay_connected(cx));
        assert_eq!(script.count::<calls::StayConnected>(), streams + 1);
    }

    /// The lobby's state shows as the core reports it, and an error the core reports is told.
    #[gpui_kit::test]
    fn the_lobby_and_errors_are_shown(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        let lobby = LobbyState {
            account: ME.into(),
            phase: OnlinePhase::Connected,
            message: None,
        };
        emit(&mut app, CoreEvent::OnlineLobby(lobby.clone()));
        assert_eq!(
            read(&mut app, &online, |online| online.lobby.clone()),
            Some(lobby)
        );
        let before = notices(&mut app);
        emit(&mut app, CoreEvent::OnlineError("Lichess is down".into()));
        assert_eq!(notices(&mut app), before + 1);
    }

    /// The core's report of the help it lends is followed, though a game holds it back here.
    #[gpui_kit::test]
    fn a_report_of_help_from_the_core_is_taken(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, online) = open(cx);
        emit(&mut app, CoreEvent::Assistance(Assistance::Arena));
        assert_eq!(
            read(&mut app, &online, |online| online.pause()),
            Some(super::super::Pause::Arena)
        );
    }

    /// An answer about both players' connections that comes once the game is over is dropped.
    #[gpui_kit::test]
    fn a_late_reading_of_the_connections_is_dropped(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        let held = script.hold::<calls::Presence>();
        start_game(&mut app, "");
        assert_eq!(held.held(), 1);
        mate(&mut app, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7", "white");
        drop(held);
        app.cx().run_until_parked();
        let (presence, latency) = read(&mut app, &online, |online| {
            (online.presence.is_none(), online.latency.len())
        });
        assert_eq!((presence, latency), (true, 0));
    }

    /// A chat line is sent trimmed to the game on the board; nothing is sent without a game or
    /// a word, and a refused line says why.
    #[gpui_kit::test]
    fn a_chat_line_goes_to_the_game(cx: &mut gpui_kit::TestAppContext) {
        use kchess_contracts::types::ChatRoom;
        let (mut app, script, online) = open(cx);
        let say = |app: &mut Started, text: &str| {
            let task = act(app, &online, |online, cx| {
                online.send_chat(text.into(), ChatRoom::Player, cx)
            });
            app.cx().foreground_executor().block_test(task)
        };
        assert!(!say(&mut app, "Good luck"), "no game");
        start_game(&mut app, "");
        assert!(!say(&mut app, "   "), "no word");
        assert!(say(&mut app, "  Good luck "));
        assert_eq!(
            script.calls::<calls::SendChat>(),
            [vec![json!(GAME), json!("player"), json!("Good luck")]]
        );
        script.fail::<calls::SendChat>("Chat is off");
        let before = notices(&mut app);
        assert!(!say(&mut app, "Thanks"));
        assert_eq!(notices(&mut app), before + 1);
    }
}
