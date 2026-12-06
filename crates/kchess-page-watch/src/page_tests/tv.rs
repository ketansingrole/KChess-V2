//! TV: the channels, the game on each, and the watched game's board, moves and buttons.

use std::time::Duration;

use kchess_contracts::types::{TvChannel, WatchPhase};
use kchess_ui_nav::page::{PageAction as _, PageView};

use super::*;
use crate::{Action, Tab, live};

fn channel_target(channel: &str) -> Value {
    json!({ "channel": channel })
}

fn game_target(game: &str) -> Value {
    json!({ "gameId": game })
}

/// A state of `session`'s feed.
fn state(session: u64, phase: &str, message: Option<&str>, kind: Option<&str>) -> CoreEvent {
    let mut state = json!({ "session": session, "phase": phase });
    if let Some(message) = message {
        state["message"] = json!(message);
    }
    if let Some(kind) = kind {
        state["kind"] = json!(kind);
    }
    CoreEvent::WatchState(from(state))
}

/// The player named at the top of the board (0) or at its foot (1).
fn player_at(page: &mut Watch, slot: usize) -> Option<String> {
    page.label(("watch-player", slot))
}

/// TV opens on Lichess's best channel and lists the channels, Featured first; a channel's row
/// watches it, asks for its other games and is kept for next time.
#[gpui_kit::test]
fn tv_lists_the_channels_and_a_row_watches_its_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert_eq!(page.watched(), [channel_target("best")]);
    assert_eq!(page.script.count::<calls::TvChannels>(), 1);
    for name in ["Featured", "Bullet", "Blitz", "Atomic"] {
        assert!(page.shows_label(name), "{name} listed");
    }

    page.click(("watch-channel", 2usize));
    assert_eq!(page.last_watched(), channel_target("blitz"));
    assert_eq!(page.selected(("watch-channel", 2usize)), Some(true));
    assert_eq!(page.selected(("watch-channel", 1usize)), Some(false));
    let games = page.script.calls::<calls::TvChannelGames>();
    assert_eq!(
        games.last().map(|args| args[0].clone()),
        Some(json!("blitz"))
    );
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).watch_channel.clone());
    assert_eq!(kept.as_deref(), Some("blitz"));

    // Featured is Lichess's own pick: it has no other games to ask for.
    let asked = page.script.count::<calls::TvChannelGames>();
    page.click(("watch-channel", 0usize));
    assert_eq!(page.last_watched(), channel_target("featured"));
    assert_eq!(page.script.count::<calls::TvChannelGames>(), asked);

    // Refresh reads the channels again.
    page.click("watch-channels-refresh");
    assert_eq!(page.script.count::<calls::TvChannels>(), 2);
}

/// The game on a channel shows on the board with its players, clocks, moves and what it is;
/// a frame of another watch is not shown.
#[gpui_kit::test]
fn a_channels_game_shows_its_players_moves_and_clocks(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(7, "other", json!({})));
    assert_eq!(
        page.read(|page| page.board_game()),
        None,
        "another watch's frame"
    );

    page.emit(frame(1, "g1", json!({})));
    assert_eq!(page.read(|page| page.board_game()).as_deref(), Some("g1"));
    assert!(page.shows("chess-board"));
    assert_eq!(player_at(&mut page, 0).as_deref(), Some("Bob"));
    assert_eq!(player_at(&mut page, 1).as_deref(), Some("Alice"));
    assert!(page.shows("watch-moves"));
    assert!(page.shows("watch-analyse"));
    assert!(page.shows("watch-stop"));
    assert_eq!(page.read(|page| page.phase), Some(WatchPhase::Connected));
    assert_eq!(page.read(|page| page.live.steps()), Some((2, 2)));
    let info = page
        .read(|page| live::info_line(page.live.frame.as_ref().expect("a frame"), &page.channels));
    assert_eq!(info, "3+2 · Rated · Blitz");
    // The head-to-head of a real pairing is asked for.
    let asked = page.script.calls::<calls::Crosstable>();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0][0].clone(), asked[0][1].clone()),
        (json!("Alice"), json!("Bob"))
    );
    // White to move: White's clock runs, Black's stands.
    let black = page.read(|page| page.live.clock(shakmaty::Color::Black, true));
    let white = page.read(|page| page.live.clock(shakmaty::Color::White, true));
    assert_eq!(black, Some(("2:55".to_string(), false)));
    assert!(white.as_ref().is_some_and(|(_, running)| *running));
}

/// A pairing that met before shows its head-to-head beside the game, top player first.
#[gpui_kit::test]
fn a_pairing_that_met_before_shows_its_head_to_head(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.answer::<calls::Crosstable>(from(json!({
            "users": { "alice": 3.5, "bob": 1.5 }, "nbGames": 5,
            "matchup": { "users": { "alice": 1.0, "bob": 0.0 }, "nbGames": 1 },
        })));
    });
    page.show();
    page.emit(frame(1, "g1", json!({})));
    assert!(page.shows("watch-h2h"));
    assert_eq!(
        page.label(("watch-h2h-row", 0usize)).as_deref(),
        Some("GM Bob: this match 0, all time 1½")
    );
    assert_eq!(
        page.label(("watch-h2h-row", 1usize)).as_deref(),
        Some("Alice: this match 1, all time 3½")
    );
    // Flipped, Alice is on top.
    page.on_page(|page, window, cx| page.act(live::Action::Flip, window, cx));
    assert_eq!(
        page.label(("watch-h2h-row", 0usize)).as_deref(),
        Some("Alice: this match 1, all time 3½")
    );
}

/// Updates that come before the core says which watch they belong to are kept and shown once
/// it does.
#[gpui_kit::test]
fn a_frame_before_the_watch_starts_is_shown_once_it_does(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    let held = page.script.hold::<calls::Watch>();
    page.show();
    page.emit(frame(1, "early", json!({})));
    assert_eq!(
        page.read(|page| page.board_game()),
        None,
        "kept for the watch"
    );
    drop(held);
    page.settle();
    assert_eq!(
        page.read(|page| page.board_game()).as_deref(),
        Some("early")
    );
}

/// Moves are stepped through, the board shows the move picked, and Back to live returns to
/// the game; a game whose moves Lichess names late says so.
#[gpui_kit::test]
fn the_moves_step_back_and_back_to_live_follows_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "g1",
        json!({
            "moves": ["e2e4", "e7e5", "g1f3"], "movesBehind": 1,
            "fen": "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
            "lastMove": "g1f3",
        }),
    ));
    assert_eq!(page.read(|page| page.live.steps()), Some((4, 4)));
    assert!(page.shows("watch-moves-behind"));
    assert!(!page.shows("watch-back-live"));
    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    assert_eq!(page.read(|page| page.live.steps()), Some((1, 4)));
    assert!(page.shows("watch-back-live"));
    page.click("watch-back-live");
    assert_eq!(page.read(|page| page.live.steps()), Some((4, 4)));

    // Behind, Analyse opens Lichess's export rather than a list short of the board.
    page.click("watch-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Opened::Exported { id, .. }] if id == "g1"),
        "{opened:?}"
    );
}

/// Analyse opens the game so far at the move looked at, Flip turns the board, and Stop ends
/// the watch: the board's place asks for something to watch.
#[gpui_kit::test]
fn analyse_flip_and_stop(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "g1", json!({})));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(actions.contains(&Action::Live(live::Action::Analyse)));
    assert!(actions.contains(&Action::Live(live::Action::Stop)));
    for action in [
        live::Action::Analyse,
        live::Action::Stop,
        live::Action::AllBoards,
    ] {
        assert!(Action::Live(action).info().id.starts_with("watch:"));
    }

    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    page.click("watch-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Opened::Pgn { ply: 1, pgn, .. }] if pgn.contains("[White \"Alice\"]")),
        "{opened:?}"
    );
    drop(opened);

    let watch = page.page.clone();
    page.in_window(move |window, cx| {
        <WatchPage as PageView>::act(&watch, Action::Live(live::Action::Flip), window, cx)
    });
    assert_eq!(player_at(&mut page, 0).as_deref(), Some("Alice"));

    page.click("watch-stop");
    assert_eq!(page.script.calls::<calls::StopWatching>(), [[json!(1)]]);
    assert_eq!(page.read(|page| page.board_game()), None);
    assert!(!page.shows("watch-stop"));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(
        actions
            .iter()
            .all(|action| matches!(action, Action::Channel(..)))
    );
}

/// A variant KChess does not play is shown but not analysed, and has no moves to try again.
#[gpui_kit::test]
fn a_variant_kchess_does_not_play_is_not_analysed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "g1",
        json!({
            "variant": "notAVariant", "moves": null,
            "movesError": "KChess does not play this variant",
        }),
    ));
    assert_eq!(page.read(|page| page.board_game()).as_deref(), Some("g1"));
    assert_eq!(page.disabled("watch-analyse"), Some(true));
    assert!(!page.shows("watch-moves-error"), "nothing to try again");
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(!actions.contains(&Action::Live(live::Action::Analyse)));
}

/// A TV game whose moves could not be fetched says why, and Try again watches it afresh.
#[gpui_kit::test]
fn moves_that_failed_to_load_are_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "g1",
        json!({ "moves": null, "movesError": "Lichess is not answering." }),
    ));
    assert!(page.shows("watch-moves-error"));
    let watches = page.watched().len();
    page.click("watch-moves-retry");
    assert_eq!(page.watched().len(), watches + 1);
    assert_eq!(page.last_watched(), channel_target("best"));
}

/// A finished game says who won and how, and offers nothing to retry once its feed ends.
#[gpui_kit::test]
fn a_finished_game_says_who_won(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "g1",
        json!({ "finished": true, "winner": "black", "status": "mate" }),
    ));
    page.emit(state(1, "ended", None, None));
    let title = page.read(|page| live::result_line(page.live.frame.as_ref().expect("a frame")));
    assert_eq!(title, "Black won · Checkmate");
    assert!(page.shows("watch-title"));
    assert!(!page.shows("watch-retry"));
}

/// A feed that drops says why and offers Try again; one Lichess refused does not; a feed that
/// stops keeps its clocks where they were.
#[gpui_kit::test]
fn a_dropped_feed_offers_try_again_and_a_refused_one_does_not(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "g1", json!({})));
    page.emit(state(1, "error", Some("The feed stopped."), None));
    assert_eq!(page.read(|page| page.phase), Some(WatchPhase::Error));
    assert!(page.shows("watch-error"));
    assert!(page.shows("watch-retry"));
    let watches = page.watched().len();
    page.click("watch-retry");
    assert_eq!(page.watched().len(), watches + 1);

    page.emit(frame(1, "g1", json!({})));
    page.emit(state(1, "error", Some("Lichess refused."), Some("refused")));
    assert!(page.shows("watch-error"));
    assert!(!page.shows("watch-retry"), "a retry would be refused again");

    // A state of another watch changes nothing.
    page.emit(state(9, "connected", None, None));
    assert_eq!(page.read(|page| page.phase), Some(WatchPhase::Error));
}

/// A watch the core cannot start says why; the page waits for nothing.
#[gpui_kit::test]
fn a_watch_that_fails_to_start_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::Watch>("Lichess is not answering");
    });
    page.show();
    assert!(page.read(|page| page.target.is_none()));
    assert!(page.read(|page| page.error.is_some()));
    assert!(page.read(|page| page.pending.is_none()));
    assert!(page.shows("watch-error"));
}

/// TV that reaches neither its channels nor a game says so in their place, and Try again reads
/// both afresh.
#[gpui_kit::test]
fn tv_out_of_reach_says_so_and_tries_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .fail::<calls::TvChannels>("Lichess is not answering")
            .fail::<calls::Watch>("Lichess is not answering");
    });
    page.show();
    assert!(page.shows("watch-try-again"));
    assert!(!page.shows(("watch-channel", 0usize)));
    page.script
        .answer::<calls::TvChannels>(from(json!([channel("blitz", "Blitz", None)])))
        .answer::<calls::Watch>(1);
    page.click("watch-try-again");
    assert_eq!(page.script.count::<calls::TvChannels>(), 2);
    assert!(page.shows(("watch-channel", 0usize)));
    assert!(page.read(|page| page.error.is_none()));
}

/// Channels that fail to load say why in the list, while a game is still shown.
#[gpui_kit::test]
fn channels_that_fail_say_why_in_the_list(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::TvChannels>("No channels");
    });
    page.show();
    page.emit(frame(1, "g1", json!({})));
    assert!(page.shows(("watch-channel", 0usize)));
    assert!(page.read(|page| page.channels_error.is_some()));
    assert!(page.shows_label("Featured"), "Featured is always there");
}

/// A channel's earlier games show under the game, each opening on the analysis board; a
/// channel that no longer lists one lets its board go.
#[gpui_kit::test]
fn a_channels_earlier_games_open_on_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    let past = |id: &str, extra: Value| {
        let mut game = json!({
            "gameId": id, "white": player("Carol"), "black": player("Dan"),
            "fen": "8/8/8/8/8/8/8/8 w - - 0 1", "orientation": "black", "lastMove": "e2e4",
        });
        for (key, value) in extra.as_object().expect("fields") {
            game[key] = value.clone();
        }
        game
    };
    page.emit(frame(
        1,
        "g1",
        json!({ "previous": [
            past("p1", json!({ "winner": "white", "status": "mate" })),
            past("p2", json!({ "status": "draw" })),
            past("p3", json!({ "status": "started" })),
        ] }),
    ));
    page.reveal(("watch-past-board", 2usize));
    page.click(("watch-past-board", 0usize));
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Opened::Exported { id, .. }] if id == "p1"),
        "{opened:?}"
    );
    drop(opened);
    page.emit(frame(
        1,
        "g1",
        json!({ "previous": [past("p2", json!({}))] }),
    ));
    assert!(page.shows(("watch-past-board", 0usize)));
    assert!(!page.shows(("watch-past-board", 1usize)));
    page.emit(frame(1, "g1", json!({ "previous": [] })));
    assert!(!page.shows(("watch-past-board", 0usize)));
}

/// The watched game's spectators' chat shows beside it once anyone wrote, and is read again
/// while the players think.
#[gpui_kit::test]
fn the_watched_games_chat_shows_beside_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.answer::<calls::GameChat>(from(
            json!([{ "user": "fan", "text": "what a move", "room": "spectator" }]),
        ));
    });
    page.show();
    page.emit(frame(1, "g1", json!({})));
    assert_eq!(page.script.calls::<calls::GameChat>(), [[json!("g1")]]);
    assert!(page.shows("watch-chat"));
    page.wait(Duration::from_secs(60));
    assert!(page.script.count::<calls::GameChat>() > 1);
}

/// A Crazyhouse game watched by its id is shown, named by its variant.
#[gpui_kit::test]
fn a_crazyhouse_game_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "zh",
        json!({ "variant": "crazyhouse", "source": "game", "channel": null }),
    ));
    assert_eq!(page.read(|page| page.board_game()).as_deref(), Some("zh"));
    assert!(page.shows("chess-board"));
    let info = page
        .read(|page| live::info_line(page.live.frame.as_ref().expect("a frame"), &page.channels));
    assert_eq!(info, "3+2 · Rated · Blitz · Crazyhouse");
}

/// The page left stops what it streams, and shown again watches again.
#[gpui_kit::test]
fn leaving_the_page_stops_the_feed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "g1", json!({})));
    let watch = page.page.clone();
    page.in_window(move |window, cx| <WatchPage as PageView>::hidden(&watch, window, cx));
    assert_eq!(page.script.calls::<calls::StopWatching>(), [[json!(1)]]);
    assert_eq!(page.read(|page| page.board_game()), None);
    let watches = page.watched().len();
    page.show();
    assert_eq!(page.watched().len(), watches + 1);
}

/// A connection to the core that comes back watches again what was watched.
#[gpui_kit::test]
fn a_reconnection_watches_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "g1", json!({})));
    let watches = page.watched().len();
    page.reconnect();
    assert_eq!(page.watched().len(), watches + 1);
    assert_eq!(page.last_watched(), channel_target("best"));
}

/// While your own game uses the connection, Watch pauses: it says so, offers no channel, and
/// watches nothing when shown.
#[gpui_kit::test]
fn your_own_game_pauses_watching(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    page.own_game(true);
    page.show();
    assert!(page.watched().is_empty());
    assert!(page.shows_label("You are in a game"));
    assert!(
        page.read_with(|page, cx| page.other_channels(cx))
            .is_empty()
    );
    page.click(("watch-channel", 1usize));
    assert!(
        page.watched().is_empty(),
        "a disabled channel watches nothing"
    );
    page.own_game(false);
    assert!(!page.shows_label("You are in a game"));
    let channels = page.read_with(|page, cx| page.other_channels(cx));
    assert!(channels.iter().any(|(key, _)| key == "blitz"));
}

/// Quick Pick offers the other channels; picking one watches it on TV, from any tab.
#[gpui_kit::test]
fn quick_pick_watches_another_channel(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    let actions = page.read_with(<WatchPage as PageView>::actions);
    let atomic = actions
        .iter()
        .find(|action| matches!(action, Action::Channel(key, _) if key == "atomic"))
        .cloned()
        .expect("Atomic offered");
    assert_eq!(atomic.info().label.as_ref(), "Watch Atomic");
    page.tab(Tab::Friends);
    let watch = page.page.clone();
    page.in_window(move |window, cx| <WatchPage as PageView>::act(&watch, atomic, window, cx));
    assert_eq!(page.read(|page| page.tab), Tab::Tv);
    assert_eq!(page.last_watched(), channel_target("atomic"));
    // The channel watched is not offered again.
    let offered = page.read_with(|page, cx| page.other_channels(cx));
    assert!(!offered.iter().any(|(key, _)| key == "atomic"));
}

/// A channel kept from before that TV no longer lists opens Lichess's best channel instead.
#[gpui_kit::test]
fn a_kept_channel_that_is_gone_opens_the_best(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.on_page(|page, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::WatchChannel(Some("gone".into())));
        page.show_channels(
            vec![TvChannel {
                key: "blitz".into(),
                label: "Blitz".into(),
                game_id: None,
                player: None,
            }],
            cx,
        );
    });
    page.tab(Tab::Friends);
    page.tab(Tab::Tv);
    assert_eq!(page.last_watched(), channel_target("best"));
}

/// A game watched by its id is followed on Following; a player's link finds the game they are
/// playing, and says so when they are not.
#[gpui_kit::test]
fn a_game_or_a_player_is_watched_by_link(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.on::<calls::CurrentGame>(|call| {
            Ok(from(json!({
                "gameId": format!("{}-game", call.username.0),
                "ongoing": call.username.0 != "idle",
            })))
        });
    });
    page.show();
    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchGame("g9".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(page.last_watched(), game_target("g9"));
    assert_eq!(
        page.read(|page| page.watched_game().map(str::to_string))
            .as_deref(),
        Some("g9")
    );

    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("busy".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.last_watched(), game_target("busy-game"));

    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("idle".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.last_watched(), game_target("busy-game"));
    assert_eq!(
        page.read(|page| page.error.clone()).as_deref(),
        Some("idle is not playing now.")
    );

    page.script
        .fail::<calls::CurrentGame>("Lichess is not answering");
    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("anyone".into()),
            window,
            cx,
        )
    });
    assert!(page.shows("watch-error"));
}
