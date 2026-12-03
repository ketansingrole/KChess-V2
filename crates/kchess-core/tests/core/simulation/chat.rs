//! A game's chat, real-time or by correspondence, while the game is played as in `live`: the
//! player says something now and then, says it again after a failed send, and the app's online
//! game (`kchess_domain::online_game`) shows the chat from the events the core sends, loading it
//! from Lichess whenever it asks to (`Effect::LoadChat`), as the app's driver does. Bob answers
//! some of the player's lines and speaks after some moves, and a spectator talks too, while the
//! game's stream drops, stalls and comes back, and the player leaves the game and returns. A
//! correspondence game was talked about before KChess first opened it, and Alice's phone, which
//! sometimes plays her move first, sometimes says something too; its gallery of spectators talks
//! whenever it likes, sometimes far more than the 150 lines lila keeps of a room. A Swiss event's,
//! an arena's (a team battle's too) and a simul's games have a gallery as well, but no players'
//! chat on lila (`RoundGame.hasChat`): neither Bob nor the gallery says anything there, while the
//! Board API still lets the player. A bot opponent greets both rooms at the start and thanks them
//! at the end, and says nothing else. As on lila (`Round.getWatcherChat`), a player sees the
//! spectators' chat only once the game is over, and a spectators' chat nobody spoke in is read as
//! empty (lila answers 404).
//!
//! After every seed: the panel shows the players' chat exactly as Lichess keeps it, each line once
//! and in order (the lines said after the game ended, which no stream hears, may be missing from
//! its end, and older lines it heard may stay at its start), and the spectators' chat likewise;
//! the spectators' chat a watcher reads is what Lichess keeps; nothing the player said reached
//! Lichess twice. And whenever the panel changes, it keeps the players' lines it showed, but for
//! a read trimming them to what Lichess keeps.
//! Once the game is over the player says "Good game", and it reaches Lichess, or the core says
//! it may have.
//!
//! The live seeds found: the panel missed the lines said while the stream was down, as the chat
//! was read only on the game's first `gameFull` (seed 0); a read Lichess failed was never asked
//! again (seed 19); and once the game ended its chat was neither read nor sent to, so a "Good
//! game" failed (seed 0). A read's answer also wiped the lines the stream brought after it was
//! asked for: no seed finds that once a player who left is exempt, so the online game's own test
//! (`a_chat_reply_keeps_the_lines_heard_after_it_was_asked_for`) holds it. The correspondence
//! seeds 0, 15 and 0 find the first three too; its seed 874 found a "Good game" whose answer was
//! lost reported as not sent, and said twice once sent again (seeds 24 and 442 then found the
//! same when the chat could not be read first). Once the spectators' room had to match too, live
//! seed 1 and correspondence seed 0 found its lines said while the stream was down missing: only
//! the players' room was read back. Checked as the panel changes, live seed 20 found a line shown
//! twice until the next read: a read answered after lines the stream had yet to bring added them
//! again, and the stream's own copy too (the online game's
//! `a_chat_reply_ahead_of_the_stream_shows_each_line_once` holds both halves). The gallery's
//! correspondence seed 143 found the players' lines pushed out of the panel, which kept 300 lines
//! in all rather than each room its own.
//! Checked while the game is played, seed 0 of every kind found the spectators' lines shown to the
//! player during the game, which lila keeps from players for fair play; live seed 2 and
//! correspondence seed 0 then found them missing at the end, as nothing read the chat once the
//! game was over; live seed 45 found the empty spectators' chat's 404 taken for a failed read.
//! Correspondence seed 267 found a line shown twice when a read ran ahead of the stream by more
//! than one line, and bot seed 264 the bot's greeting shown twice: with no line heard yet in a
//! room, a read's lines are all ones the stream may still bring.

use futures_util::future::join;
use kchess_contracts::CoreEvent;
use kchess_contracts::types::ChatLine;
use kchess_domain::online_game::model::{
    ChatEntry, ChatRoom, Ctx, Effect, GamePhase, Model, Op, Reply,
};
use kchess_testkit::random::{self, Rng};
use serde_json::json;
use std::time::Duration;
use tokio::time::Instant;

use super::{check_live, open, paused, play_live, resume, settles, tracing};
use crate::lichess_sim::{SimLichess, Speed, chat};
use crate::signed_in::Profile;

const GAME: &str = "Chat1234";
/// Légal's mate: thirteen plies, white mates.
const SCRIPT: [&str; 13] = [
    "e2e4", "e7e5", "g1f3", "d7d6", "f1c4", "c8g4", "b1c3", "g7g6", "f3e5", "g4d1", "c4f7", "e8e7",
    "c3d5",
];

/// What was said in the correspondence game before KChess first opened it.
const HISTORY: [(&str, &str, &str); 3] = [
    (chat::PLAYER, "Bob", "Good luck"),
    (chat::PLAYER, "Alice", "You too"),
    (chat::SPECTATOR, "Carol", "Following this one"),
];

/// What the app knows of the game at each moment: the player's account, chat shown.
fn ctx() -> Ctx {
    Ctx {
        now: 0.0,
        active_account: "alice".into(),
        chat_enabled: true,
    }
}

/// The app's online game, fed the core's events as the app feeds them.
struct Panel<'a> {
    profile: &'a Profile,
    model: Model,
    /// How many of the core's events it has read.
    read: usize,
    /// Each load of the chat: its failure, if it failed.
    loads: Vec<Option<String>>,
    /// Each time the panel dropped players' lines it showed while it showed no more than lila
    /// keeps: how many it showed before, and after.
    dropped: Vec<(usize, usize)>,
    /// How many spectators' lines the panel showed each time it showed any while the game was
    /// played: Lichess shows a player none until the game is over (`Round.getWatcherChat`).
    kibitzed: Vec<usize>,
}

impl<'a> Panel<'a> {
    fn new(profile: &'a Profile) -> Panel<'a> {
        Panel {
            profile,
            model: Model::idle(),
            read: 0,
            loads: Vec::new(),
            dropped: Vec::new(),
            kibitzed: Vec::new(),
        }
    }

    /// How many players' lines the panel shows.
    fn players(&self) -> usize {
        self.model.chat.iter().filter(|line| line.players()).count()
    }

    /// Notes a change that dropped players' lines the panel showed, `before` of them: only a read
    /// of the chat may, down to what lila keeps.
    fn check_kept(&mut self, before: usize) {
        let after = self.players();
        if after < before.min(chat::KEPT) {
            self.dropped.push((before, after));
        }
        let watching = self.model.chat.len() - after;
        if self.model.online_phase == GamePhase::Playing && watching > 0 {
            self.kibitzed.push(watching);
        }
    }

    /// Reads the events the core sent since the last read: the chats they ask to load.
    fn hear(&mut self) -> Vec<String> {
        let events = self.profile.events();
        let mut loads = Vec::new();
        for (name, payload) in &events[self.read..] {
            let before = self.players();
            let outcome = match CoreEvent::from_wire(name, payload.clone()) {
                Some(CoreEvent::OnlineEvent(event)) => self.model.event(&event, &ctx()),
                Some(CoreEvent::OnlineState(report)) => self.model.connection(&report, &ctx()),
                _ => continue,
            };
            self.check_kept(before);
            for effect in outcome.effects {
                if let Effect::LoadChat { id } = effect {
                    loads.push(id);
                }
            }
        }
        self.read = events.len();
        loads
    }

    /// Loads game `id`'s chat as the app's driver does: the events that arrived while the answer
    /// was on its way land first. Returns the loads those events asked for.
    async fn load(&mut self, id: String) -> Vec<String> {
        let begun = self.model.begin(Op::Chat(id.clone()), &ctx());
        let Some(pending) = begun.pending else {
            return Vec::new();
        };
        let answer = self
            .profile
            .core
            .call("onlineChat", vec![json!(id)])
            .await
            .map(|lines| serde_json::from_value::<Vec<ChatLine>>(lines).expect("chat lines"));
        let more = self.hear();
        self.loads
            .push(answer.as_ref().err().map(|cause| cause.message.clone()));
        let reply = match answer {
            Ok(lines) => Reply::Chat(
                lines
                    .into_iter()
                    .map(|line| ChatEntry {
                        user: Some(line.user),
                        text: Some(line.text),
                        room: line.room,
                    })
                    .collect(),
            ),
            Err(_) => Reply::Failed,
        };
        let before = self.players();
        self.model.settle(&pending, reply, &ctx());
        self.check_kept(before);
        more
    }

    /// Reads the core's events, and loads every chat they ask for.
    async fn follow(&mut self) {
        let mut queue = self.hear();
        while let Some(id) = queue.pop() {
            let more = self.load(id).await;
            queue.extend(more);
        }
    }

    /// The lines the panel shows in `room`: who said each, and what.
    fn shown(&self, room: ChatRoom) -> Vec<(String, String)> {
        self.model
            .chat
            .iter()
            .filter(|line| line.room == room)
            .map(|line| {
                (
                    line.user.clone().unwrap_or_default(),
                    line.text.clone().unwrap_or_default(),
                )
            })
            .collect()
    }
}

/// What the player said: each line with whether its send failed.
#[derive(Debug, Default)]
struct Said {
    sends: Vec<(String, &'static str, bool)>,
    /// The "Good game" said once the game was over: the last send's failure, if it failed.
    after: Option<Option<String>>,
}

/// What the player says once the game is over.
const GOOD_GAME: &str = "Good game";

/// A send Lichess may have done: the player looks at the chat rather than send it again.
fn unsure(cause: &kchess_contracts::CoreError) -> bool {
    cause.message.starts_with("Lichess may have sent")
}

/// The player talks while the game is on: a new line now and then, in either room, and the same
/// line again after a send that failed. The panel follows the core's events meanwhile.
async fn talk(panel: &mut Panel<'_>, sim: &SimLichess, rng: &mut Rng) -> Said {
    let mut said = Said::default();
    let mut retry: Option<(String, &'static str)> = None;
    let mut count = 0;
    while !sim.over(GAME) {
        panel.follow().await;
        if rng.chance(20) {
            let (text, room) = retry.take().unwrap_or_else(|| {
                count += 1;
                let room = if rng.chance(20) {
                    chat::SPECTATOR
                } else {
                    chat::PLAYER
                };
                (format!("Alice {count}"), room)
            });
            let sent = panel
                .profile
                .core
                .call("sendChat", vec![json!(GAME), json!(room), json!(text)])
                .await;
            if sent.as_ref().is_err_and(|cause| !unsure(cause)) && rng.chance(50) {
                retry = Some((text.clone(), room));
            }
            said.sends.push((text, room, sent.is_err()));
        }
        tokio::time::sleep(Duration::from_millis(100 + rng.below(2_000) as u64)).await;
    }
    // Once the game is over, a "Good game", as the panel's presets offer, until one is sent.
    if rng.chance(50) {
        for _ in 0..5 {
            let sent = panel
                .profile
                .core
                .call(
                    "sendChat",
                    vec![json!(GAME), json!(chat::PLAYER), json!(GOOD_GAME)],
                )
                .await;
            said.after = Some(sent.as_ref().err().map(|cause| cause.message.clone()));
            if sent.as_ref().is_ok() || sent.as_ref().is_err_and(unsure) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1_000 + rng.below(5_000) as u64)).await;
        }
    }
    said
}

/// The panel shows Lichess's chat in `room`: `shown` is a run of everything said there, `lines`,
/// from no later than the first line lila keeps (older lines heard may stay), to its end but for
/// lines said once the game ended (`said_while_on` and on), which may be missing.
fn shows_all(shown: &[(String, String)], lines: &[(String, String)], said_while_on: usize) -> bool {
    let kept_from = lines.len().saturating_sub(chat::KEPT);
    (0..=kept_from)
        .any(|start| lines[start..].starts_with(shown) && start + shown.len() >= said_while_on)
}

/// The game a seed plays.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A real-time game.
    Live,
    /// A correspondence game, talked about before KChess opens it, with a gallery.
    Correspondence,
    /// A round of a Swiss event: its players have no chat on the web, so Bob says nothing, and
    /// it draws a gallery.
    Swiss,
    /// An arena's pairing: likewise.
    Arena,
    /// A simul's board, Bob its host: likewise.
    Simul,
    /// A real-time game against Bob as a bot: it greets both rooms and says goodbye in both,
    /// and a gallery watches.
    Bot,
}

fn simulate(seed: u64, rng: &mut Rng, kind: Kind) {
    let speed = if kind == Kind::Correspondence {
        Speed::Correspondence
    } else {
        Speed::Rapid
    };
    paused(async {
        let started = Instant::now();
        let mut sim = SimLichess::new(seed)
            .with_game(GAME, speed, SCRIPT.to_vec())
            .with_chat(GAME);
        match kind {
            // A correspondence game is talked about before KChess first opens it, and its
            // spectators talk whenever they like while it is on.
            Kind::Correspondence => {
                sim = sim.with_chat_history(GAME, &HISTORY).with_spectators(GAME)
            }
            Kind::Swiss => sim = sim.in_swiss(GAME).with_spectators(GAME),
            Kind::Arena => sim = sim.in_arena(GAME).with_spectators(GAME),
            Kind::Simul => sim = sim.in_simul(GAME).with_spectators(GAME),
            Kind::Bot => sim = sim.against_bot(GAME).with_spectators(GAME),
            Kind::Live => {}
        }
        let profile = open(&sim);
        let mut panel = Panel::new(&profile);
        assert!(
            resume(&profile, &sim, GAME, started).await,
            "the game was on"
        );
        let (mut play_rng, mut talk_rng) = (Rng::new(rng.next_u64()), Rng::new(rng.next_u64()));
        let (run, said) = join(
            play_live(&profile, &sim, GAME, &SCRIPT, &mut play_rng),
            talk(&mut panel, &sim, &mut talk_rng),
        )
        .await;
        check_live(&profile, &sim, GAME, &SCRIPT, &run).await;
        let (players, players_on) = sim.chat(GAME, chat::PLAYER);
        let (spectators, spectators_on) = sim.chat(GAME, chat::SPECTATOR);
        let context = |panel: &Panel| {
            format!(
                "the panel shows players {:?} and spectators {:?}; Lichess has players \
                 {players:?} ({players_on} while on) and spectators {spectators:?} \
                 ({spectators_on} while on); loads {:?}; dropped {:?}; said {said:?}; \
                 faults {:?}; run {run:?}",
                panel.shown(ChatRoom::Player),
                panel.shown(ChatRoom::Spectator),
                panel.loads,
                sim.chat_dropped(GAME),
                sim.faults(),
            )
        };
        if tracing() {
            eprintln!("{} at {:?}", context(&panel), Instant::now() - started);
        }
        // The game's last events reach the panel, and the loads they ask for land; unless the
        // player had left the game when it ended, so the board never heard, nor the panel.
        let since = Instant::now();
        if !run.ended_away {
            loop {
                panel.follow().await;
                let shown = panel.shown(ChatRoom::Player);
                let watched = panel.shown(ChatRoom::Spectator);
                if shows_all(&shown, &players, players_on)
                    && shows_all(&watched, &spectators, spectators_on)
                    || since.elapsed() > super::SETTLE
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        assert!(
            run.ended_away || shows_all(&panel.shown(ChatRoom::Player), &players, players_on),
            "the players' chat is not Lichess's: {}",
            context(&panel)
        );
        // The panel showed no spectators' line while the game was played.
        assert!(
            panel.kibitzed.is_empty(),
            "the panel showed spectators' lines during the game: {:?}: {}",
            panel.kibitzed,
            context(&panel)
        );
        // The spectators never pushed the players' lines out of the panel.
        assert!(
            panel.dropped.is_empty(),
            "the panel dropped players' lines it showed (before, after): {:?}: {}",
            panel.dropped,
            context(&panel)
        );
        // Nothing the player said reached Lichess twice: a send whose answer was lost was read
        // back from the chat, not sent again.
        for line in players.iter().chain(&spectators) {
            let times = players
                .iter()
                .chain(&spectators)
                .filter(|said| *said == line)
                .count();
            assert!(
                line.0 != "Alice" || times == 1,
                "{line:?} reached Lichess {times} times: {}",
                context(&panel)
            );
        }
        // The game's chat stays open once it is over: a "Good game" reaches Lichess. A game left
        // before it ended is no longer the board's to chat in.
        if let Some(failed) = said.after.as_ref().filter(|_| !run.ended_away) {
            let unsure = failed
                .as_deref()
                .is_some_and(|failed| failed.starts_with("Lichess may have sent"));
            assert!(
                unsure
                    || failed.is_none()
                        && players.contains(&("Alice".to_string(), GOOD_GAME.to_string())),
                "the \"Good game\" after the game failed: {}",
                context(&panel)
            );
        }
        // The spectators' chat too, those said while the stream was down included.
        assert!(
            run.ended_away
                || shows_all(
                    &panel.shown(ChatRoom::Spectator),
                    &spectators,
                    spectators_on
                ),
            "the spectators' chat is not Lichess's: {}",
            context(&panel)
        );
        // A watcher reads the spectators' chat as Lichess keeps it, asking again while Lichess is
        // unavailable.
        let watched = std::cell::RefCell::new(None);
        settles(
            || format!("the spectators' chat read {:?}", watched.borrow()),
            async || {
                let read = profile.core.call("gameChat", vec![json!(GAME)]).await;
                let lines: Option<Vec<(String, String)>> = read.ok().map(|lines| {
                    serde_json::from_value::<Vec<ChatLine>>(lines)
                        .expect("chat lines")
                        .into_iter()
                        .map(|line| (line.user, line.text))
                        .collect()
                });
                let kept = &spectators[spectators.len().saturating_sub(chat::KEPT)..];
                let same = lines.as_deref() == Some(kept);
                *watched.borrow_mut() = lines;
                same
            },
        )
        .await;
        profile.core.close().await;
    });
}

#[test]
fn random_live_chats_show_what_lichess_has() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Live);
    });
}

#[test]
fn random_correspondence_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Correspondence);
    });
}

#[test]
fn random_swiss_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Swiss);
    });
}

#[test]
fn random_arena_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Arena);
    });
}

#[test]
fn random_simul_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Simul);
    });
}

#[test]
fn random_bot_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Bot);
    });
}

/// Seeds past those each run tries that found a failure, replayed every run.
#[test]
fn chat_failures_found_past_the_first_seeds_stay_fixed() {
    for (seed, kind) in [
        // A "Good game" whose answer was lost was reported as not sent, and said twice.
        (874, Kind::Correspondence),
        // A line sent again after a lost answer, the chat unread before it, was said twice.
        (442, Kind::Live),
        // A busy gallery pushed the players' lines out of the panel.
        (143, Kind::Correspondence),
        // A bot's greeting, the first line of a chat nobody had spoken in, showed twice: the
        // stream brought it after a read already had.
        (264, Kind::Bot),
    ] {
        // As `random::check` runs seed `seed`.
        let mut rng = Rng::new(seed);
        let derived = rng.next_u64();
        simulate(derived, &mut rng, kind);
    }
}
