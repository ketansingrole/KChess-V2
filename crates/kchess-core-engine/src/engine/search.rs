//! Computer moves. One warm engine process serves consecutive moves; a new search supersedes
//! the one running (`SUPERSEDED`), and the process goes after two idle minutes.
//!
//! A move is the engine's at a level's strength (`best_move`), or one people of a rating would
//! play (`human_move`): a search of several lines at full strength, one of which
//! `kchess_domain::games::human` picks.
//!
//! `best_move` (and `human_move`) takes its place in line and supersedes the running search as
//! soon as it is called, before its future is polled; the search itself runs inside the returned
//! future. Dropping that future ends the search.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::{BoxFuture, ready};
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::job::{self, Line, Place};
use super::scheduler::Priority;
use super::slot::EngineSlot;
use super::status::{EngineTrust, computer_playing};
use super::uci::{UciController, truncate_for_log};
use super::{EngineContext, random_unit};
use crate::tasks::{aborted as signal_aborted, lock};
use crate::time::now_ms;
use kchess_contracts::check::{Moves, check};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::BestMoveOptions;
use kchess_domain::games::human::{self, Candidate};
use kchess_domain::js::number_to_string as js_number;
use kchess_domain::training::guess::Eval;
use kchess_domain::training::uci_info::parse_info;

/// The message a superseded search rejects with.
pub const SUPERSEDED: &str = "Engine search superseded.";
/// The start position when a request gives none.
const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// How long an idle warm engine is kept.
const WARM_IDLE: Duration = Duration::from_secs(120);

/// The random source for the weakest levels' random moves; tests replace it.
#[doc(hidden)]
pub type RandomSource = Arc<dyn Fn() -> f64 + Send + Sync>;

/// `EngineLevelInfo` for the level asked for.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LevelProfile {
    time: f64,
    #[serde(default)]
    uci_elo: Option<f64>,
    #[serde(default)]
    skill: Option<f64>,
    #[serde(default)]
    random_move: Option<f64>,
}

/// How strong the move is: the engine's at a level, or one people of a rating would play, or
/// the engine's best at full strength with its score (`best_line`).
#[derive(Clone, Debug)]
enum Strength {
    Level(String),
    Human(u32),
    Line,
}

/// A search's move, and its score for the side to move when the engine told one.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub uci: String,
    pub score: Option<Eval>,
}

impl std::fmt::Display for Strength {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Strength::Level(level) => write!(f, "level={level}"),
            Strength::Human(rating) => write!(f, "rating={rating}"),
            Strength::Line => write!(f, "line"),
        }
    }
}

/// A validated request, ready to search.
struct Request {
    moves: Vec<String>,
    fen: Option<String>,
    movetime: Option<f64>,
    chess960: bool,
    /// Fairy-Stockfish's name of the variant (`UCI_Variant`), for a variant game.
    variant: Option<&'static str>,
    strength: Strength,
    configured: String,
}

/// The search service's state.
#[derive(Default)]
struct State {
    /// Bumped by every `stop_engine`; a search that sees a newer value was superseded.
    generation: u64,
    /// The searches in progress or in line, by the connection that asked (each window plays its
    /// own computer game), with the ticket that identifies each.
    active: HashMap<u64, (u64, CancellationToken)>,
    ticket: u64,
    last_move_at: i64,
    /// The searches in the order they were asked for.
    line: Line,
}

struct Shared {
    ctx: EngineContext,
    random: RandomSource,
    trust: EngineTrust,
    state: Mutex<State>,
    warm: Arc<EngineSlot>,
}

/// The computer's search. Cloning shares the same engine and state.
#[derive(Clone)]
pub struct Search {
    shared: Arc<Shared>,
}

/// Runs when a search ends, however it ends, before the next search in line may start.
struct Finish {
    shared: Arc<Shared>,
    connection: u64,
    ticket: u64,
}

impl Drop for Finish {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        if state
            .active
            .get(&self.connection)
            .is_some_and(|(ticket, _)| *ticket == self.ticket)
        {
            state.active.remove(&self.connection);
        }
        if state.active.is_empty() {
            self.shared.warm.release();
        }
    }
}

/// A search's epoch, ticket, token and place in line.
type Ticket = (u64, u64, CancellationToken, Place);

impl Search {
    pub fn new(ctx: EngineContext) -> Search {
        Search::with_random(ctx, Arc::new(random_unit))
    }

    /// `new` with the random source for the weakest levels' random moves replaced.
    #[doc(hidden)]
    pub fn with_random(ctx: EngineContext, random: RandomSource) -> Search {
        Search {
            shared: Arc::new(Shared {
                warm: EngineSlot::new(ctx.clone(), WARM_IDLE),
                ctx,
                random,
                trust: EngineTrust::default(),
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// The engine budget the scheduler grants searches.
    pub fn engine_threads(&self) -> usize {
        self.shared.ctx.scheduler.search_threads()
    }

    /// An engine path the frontends may persist.
    pub fn trust_engine_path(&self, path: &Path) {
        self.shared.trust.trust(path);
    }

    pub fn is_trusted_engine_path(&self, path: &Path) -> bool {
        self.shared
            .trust
            .is_trusted(path, &self.shared.ctx.locations.managed_dir)
    }

    /// Supersedes every search (settings, a live game, closing); with `close`, also ends the warm
    /// engine and its idle timer.
    #[doc(hidden)]
    pub fn stop_engine(&self, close: bool) {
        let mut state = lock(&self.shared.state);
        state.generation += 1;
        for (_, token) in state.active.values() {
            token.cancel();
        }
        if close {
            self.shared.warm.close();
        }
    }

    /// Stops the search `connection` asked for (a window's takeback or teardown); other windows'
    /// computer games carry on.
    pub fn stop_connection(&self, connection: u64) {
        if let Some((_, token)) = lock(&self.shared.state).active.get(&connection) {
            token.cancel();
        }
    }

    /// Stops and closes the engine, forgets trusted paths and the last move.
    pub fn reset_engine(&self) {
        self.stop_engine(true);
        self.shared.trust.clear();
        lock(&self.shared.state).last_move_at = 0;
    }

    /// A search runs, or a move was computed within `within_ms`.
    #[doc(hidden)]
    pub fn computer_playing(&self, within_ms: i64) -> bool {
        let state = lock(&self.shared.state);
        computer_playing(
            !state.active.is_empty(),
            state.last_move_at,
            within_ms,
            now_ms(),
        )
    }

    /// The engine's move from the position the
    /// moves reach, at the level's strength. Invalid input is refused at once; otherwise the
    /// search supersedes the one the same connection asked for, and waits its turn in line
    /// behind other connections' searches.
    #[doc(hidden)]
    pub fn best_move(
        &self,
        moves: Value,
        level: &str,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<String>> {
        let strength = Strength::Level(level.to_string());
        moved(self.checked_search(moves, strength, configured, options))
    }

    /// The engine's best move at full strength from the position the moves reach, with its
    /// score for the side to move. In line, superseded and stopped as `best_move` is.
    #[doc(hidden)]
    pub fn best_line(
        &self,
        moves: Value,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<Found>> {
        self.checked_search(moves, Strength::Line, configured, options)
    }

    /// The move people rated `rating` would play from the position the moves reach: one search
    /// of `human::LINES` lines at full strength, for the rating's time (or `movetime`), and one
    /// of them drawn as they would choose it. In line, superseded and stopped as `best_move` is.
    #[doc(hidden)]
    pub fn human_move(
        &self,
        moves: Value,
        rating: u32,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<String>> {
        moved(self.checked_search(moves, Strength::Human(rating), configured, options))
    }

    /// `best_move` or `human_move` with its arguments checked as the core checks them.
    fn checked_search(
        &self,
        moves: Value,
        strength: Strength,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<Found>> {
        let checked = check::<Moves>(moves).and_then(|Moves(moves)| {
            let options = match options {
                Value::Null => BestMoveOptions::default(),
                options => check::<BestMoveOptions>(options)?,
            };
            Ok((moves, options))
        });
        let (moves, options) = match checked {
            Ok(checked) => checked,
            Err(refusal) => return Box::pin(ready(Err(CoreError::new(refusal)))),
        };
        self.search_with_settings(moves, strength, options, ready(Ok(configured.to_string())))
    }

    /// Register before settings are read, so stop/suspend also cancel that wait.
    pub fn best_move_with_settings<'a>(
        &self,
        moves: Vec<String>,
        level: &str,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<String>> {
        let strength = Strength::Level(level.to_string());
        moved(self.search_with_settings(moves, strength, options, configured))
    }

    /// `best_line` with the engine settings still to be read.
    pub fn best_line_with_settings<'a>(
        &self,
        moves: Vec<String>,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<Found>> {
        self.search_with_settings(moves, Strength::Line, options, configured)
    }

    /// `best_move_with_settings` for the move people rated `rating` would play.
    pub fn human_move_with_settings<'a>(
        &self,
        moves: Vec<String>,
        rating: u32,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<String>> {
        moved(self.search_with_settings(moves, Strength::Human(rating), options, configured))
    }

    fn search_with_settings<'a>(
        &self,
        moves: Vec<String>,
        strength: Strength,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<Found>> {
        let mut request = match prepare(moves, options, strength, "") {
            Ok(request) => request,
            Err(cause) => return Box::pin(ready(Err(cause))),
        };
        let connection = crate::connection::current_or_app();
        let (epoch, ticket, token, place) = self.register(connection);
        let shared = Arc::clone(&self.shared);
        Box::pin(async move {
            // Declared before the finish bookkeeping, which so runs first: then the next search
            // may start.
            let mut place = place;
            let _finish = Finish {
                shared: Arc::clone(&shared),
                connection,
                ticket,
            };
            let mut key = String::new();
            let outcome = async {
                // In line even when the settings wait is cancelled.
                place.turn().await;
                request.configured = job::configured(&token, configured).await?;
                attempt(&shared, &request, epoch, &token, &mut key).await
            }
            .await;
            outcome.map_err(|cause| {
                let fen = match &request.fen {
                    Some(fen) => format!("fen={}", truncate_for_log(fen, 60)),
                    None => "startpos".to_string(),
                };
                let shown_key = if key.is_empty() { "unstarted" } else { &key };
                let context = format!(
                    "{} moves={} engine={} {fen}",
                    request.strength,
                    request.moves.len(),
                    truncate_for_log(shown_key, 80),
                );
                let labels = ("Engine search superseded", "Engine search failed");
                if job::interrupted(
                    &*shared.ctx.host,
                    "engine",
                    labels,
                    &context,
                    &cause,
                    &token,
                ) {
                    CoreError::aborted(SUPERSEDED)
                } else {
                    cause
                }
            })
        })
    }

    /// The synchronous part of `bestMove`: supersedes `connection`'s search, takes a ticket and
    /// queues behind the last search in line.
    fn register(&self, connection: u64) -> Ticket {
        let mut state = lock(&self.shared.state);
        let epoch = state.generation;
        state.ticket += 1;
        let ticket = state.ticket;
        let token = CancellationToken::new();
        if let Some((_, superseded)) = state.active.insert(connection, (ticket, token.clone())) {
            superseded.cancel();
        }
        self.shared.warm.keep();
        state.last_move_at = now_ms();
        let place = state.line.join();
        (epoch, ticket, token, place)
    }
}

/// Checks the moves reach a position from the options' start.
fn prepare(
    moves: Vec<String>,
    options: BestMoveOptions,
    strength: Strength,
    configured: &str,
) -> Result<Request> {
    let chess960 = options.chess960 == Some(true);
    let start = options.fen.as_deref().unwrap_or(INITIAL_FEN);
    let invalid = || CoreError::new("Invalid computer position or move history.");
    let fairy = options
        .variant
        .filter(|variant| variant.fairy_name().is_some());
    let variant = fairy.and_then(kchess_domain::variant::Variant::fairy_name);
    let moves = match fairy {
        // Another variant's moves (drops among them) replay by its rules, and go as they are.
        Some(variant) => {
            kchess_domain::replay::replay_setup_count(variant, start, &moves)
                .filter(|count| *count == moves.len())
                .ok_or_else(invalid)?;
            moves
        }
        // The rules write castling king-takes-rook; with `UCI_Chess960` off the engine rejects
        // that.
        _ => kchess_domain::replay::engine_line(start, &moves, chess960).ok_or_else(invalid)?,
    };
    Ok(Request {
        moves,
        fen: options.fen,
        movetime: options.movetime.map(|ms| ms as f64),
        chess960,
        variant,
        strength,
        configured: configured.to_string(),
    })
}

/// The level's search profile.
fn level_profile(level: &str) -> Result<LevelProfile> {
    let info = kchess_domain::training::engine_levels::info(level)
        .ok_or_else(|| CoreError::new(format!("Unknown engine level {level}.")))?;
    Ok(LevelProfile {
        time: info.time,
        uci_elo: info.uci_elo,
        skill: info.skill,
        random_move: info.random_move,
    })
}

/// One attempt at the search: waits in line, locates the engine, reuses or starts the warm
/// process, and searches under the scheduler's lease.
async fn attempt(
    shared: &Arc<Shared>,
    request: &Request,
    epoch: u64,
    token: &CancellationToken,
    key: &mut String,
) -> Result<Found> {
    // A `stop_engine` moves the generation: checked before the engine is found, once the
    // engine budget is granted, and once the engine is ready.
    let wanted = || job::still_wanted(token, epoch, lock(&shared.state).generation);
    wanted()?;
    let located = shared
        .warm
        .locate(&request.configured, request.variant.is_some())
        .await?;
    key.clone_from(&located.key);
    wanted()?;
    let target = shared.warm.open(&located, || token.is_cancelled())?.uci;
    let profile = match &request.strength {
        Strength::Level(level) => Some(level_profile(level)?),
        // Full strength: the strongest level's profile.
        Strength::Line => Some(level_profile("max")?),
        Strength::Human(_) => None,
    };
    shared
        .ctx
        .lease(Priority::Computer, token, async {
            wanted()?;
            target.ready().await?;
            wanted()?;
            target.write("ucinewgame")?;
            match (&request.strength, &profile) {
                (Strength::Level(_) | Strength::Line, Some(profile)) => {
                    search_under_lease(shared, request, profile, &target, token).await
                }
                (Strength::Human(rating), _) => {
                    human_search(shared, request, *rating, &target, token)
                        .await
                        .map(|uci| Found { uci, score: None })
                }
                (Strength::Level(level), None) => {
                    Err(CoreError::new(format!("Unknown engine level {level}.")))
                }
                (Strength::Line, None) => Err(CoreError::new("Unknown engine level max.")),
            }
        })
        .await
}

/// The options every computer search sends: its threads, hash, rules and strength, with the
/// variant first (a warm Fairy-Stockfish keeps the one it played last). The warm process keeps
/// the previous search's options and only changed values are sent, so each search sets them all.
fn search_options<'a>(
    request: &'a Request,
    threads: &'a str,
    chess960: &'a str,
    strength: [(&'a str, &'a str); 3],
) -> Vec<(&'a str, &'a str)> {
    let mut options = vec![
        ("Threads", threads),
        ("Hash", "64"),
        ("UCI_Chess960", chess960),
    ];
    options.extend(strength);
    if let Some(variant) = request.variant {
        options.insert(0, ("UCI_Variant", variant));
    }
    options
}

/// The move people of `rating` would play, under the engine budget: `human::LINES` lines at full
/// strength, to the rating's depth and for its time, and one of them drawn (`human::pick`). An
/// engine that tells no scores plays its own move.
async fn human_search(
    shared: &Arc<Shared>,
    request: &Request,
    rating: u32,
    target: &UciController,
    token: &CancellationToken,
) -> Result<String> {
    let threads = shared.ctx.scheduler.search_threads().to_string();
    let chess960 = request.chess960.to_string();
    let lines = human::LINES.to_string();
    let strength = [
        ("UCI_LimitStrength", "false"),
        ("Skill Level", "20"),
        ("MultiPV", lines.as_str()),
    ];
    target
        .ensure_options(&search_options(request, &threads, &chess960, strength))
        .await?;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    target.write(&job::position_command(
        request.fen.as_deref(),
        &request.moves,
    ))?;
    let movetime = request.movetime.unwrap_or(human::movetime(rating) as f64);
    // The latest line of each rank, the best first. Scores are the side to move's.
    let found: Arc<Mutex<Vec<Option<Candidate>>>> =
        Arc::new(Mutex::new(vec![None; human::LINES as usize]));
    let sink = Arc::clone(&found);
    let command = format!(
        "go depth {} movetime {}",
        human::depth(rating),
        js_number(movetime)
    );
    let timeout = Duration::from_millis(15_000f64.max(movetime + 10_000.0) as u64);
    let response = target
        .search(
            &command,
            move |line: &str| {
                let Some(info) = parse_info(line, true) else {
                    return;
                };
                let rank = info.line.rank;
                if !(rank >= 1.0 && rank <= f64::from(human::LINES)) {
                    return;
                }
                let Some(uci) = info.line.pv.first().cloned() else {
                    return;
                };
                if let Some(slot) = lock(&sink).get_mut(rank as usize - 1) {
                    *slot = Some(Candidate {
                        uci,
                        cp: info.line.cp,
                        mate: info.line.mate,
                    });
                }
            },
            Some(timeout),
            Some(token),
        )
        .await?;
    let candidates: Vec<Candidate> = lock(&found).iter().flatten().cloned().collect();
    let mv = human::pick(&candidates, rating, (shared.random)())
        .or_else(|| response.split_whitespace().nth(1).map(str::to_string));
    match mv {
        Some(mv) if !mv.is_empty() && mv != "(none)" && mv != "0000" => Ok(mv),
        _ => Err(CoreError::new("Stockfish found no legal move.")),
    }
}

/// The part of a search that holds the engine budget: options, position, `go`, and the move.
async fn search_under_lease(
    shared: &Arc<Shared>,
    request: &Request,
    profile: &LevelProfile,
    target: &UciController,
    token: &CancellationToken,
) -> Result<Found> {
    // Chess960 is set every time: the warm engine may have played a Chess960 game before. One
    // line, where a move people would play searched several.
    let threads = shared.ctx.scheduler.search_threads().to_string();
    let elo = profile.uci_elo.filter(|elo| *elo != 0.0);
    let strength = match elo {
        Some(elo) => ("UCI_Elo", js_number(elo)),
        None => ("Skill Level", js_number(profile.skill.unwrap_or(20.0))),
    };
    let chess960 = request.chess960.to_string();
    let limit = elo.is_some().to_string();
    let strength = [
        ("UCI_LimitStrength", limit.as_str()),
        (strength.0, strength.1.as_str()),
        ("MultiPV", "1"),
    ];
    target
        .ensure_options(&search_options(request, &threads, &chess960, strength))
        .await?;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    let movetime = request.movetime.unwrap_or(profile.time);
    target.write(&job::position_command(
        request.fen.as_deref(),
        &request.moves,
    ))?;
    let random = (shared.random)() < profile.random_move.unwrap_or(0.0);
    let legal: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&legal);
    // The latest score of the best line, from the side to move.
    let scored: Arc<Mutex<Option<Eval>>> = Arc::new(Mutex::new(None));
    let score_sink = Arc::clone(&scored);
    let command = if random {
        "go perft 1".to_string()
    } else {
        format!("go movetime {}", js_number(movetime))
    };
    let timeout = Duration::from_millis(15_000f64.max(movetime + 10_000.0) as u64);
    let response = target
        .search(
            &command,
            move |line: &str| {
                if let Some(mv) = perft_move(line) {
                    lock(&sink).push(mv);
                } else if let Some(score) = best_score(line) {
                    *lock(&score_sink) = Some(score);
                }
            },
            Some(timeout),
            Some(token),
        )
        .await?;
    let mv = if random {
        let moves = lock(&legal).clone();
        if moves.is_empty() {
            None
        } else {
            let index = ((shared.random)() * moves.len() as f64).floor() as usize;
            moves.get(index.min(moves.len() - 1)).cloned()
        }
    } else {
        response.split_whitespace().nth(1).map(str::to_string)
    };
    match mv {
        Some(mv) if !mv.is_empty() && mv != "(none)" && mv != "0000" => Ok(Found {
            uci: mv,
            // A random move is not the line the engine scored.
            score: if random { None } else { *lock(&scored) },
        }),
        _ => Err(CoreError::new("Stockfish found no legal move.")),
    }
}

/// The score of an `info` line of the best line, from the side to move.
fn best_score(line: &str) -> Option<Eval> {
    let info = parse_info(line, true)?;
    if info.line.rank != 1.0 {
        return None;
    }
    match (info.line.mate, info.line.cp) {
        (Some(mate), _) => Some(Eval::Mate(mate as i32)),
        (None, Some(cp)) => Some(Eval::Cp(cp as i32)),
        (None, None) => None,
    }
}

/// A search's move alone.
fn moved<'a>(search: BoxFuture<'a, Result<Found>>) -> BoxFuture<'a, Result<String>> {
    Box::pin(async move { search.await.map(|found| found.uci) })
}

/// A `go perft 1` line `e2e4: 1` names one legal move.
fn perft_move(line: &str) -> Option<String> {
    let (mv, count) = line.split_once(": ")?;
    let bytes = mv.as_bytes();
    let square =
        |file: u8, rank: u8| (b'a'..=b'h').contains(&file) && (b'1'..=b'8').contains(&rank);
    // A move, a promotion (to a king in Antichess), or a Crazyhouse drop (`P@e3`).
    let shaped = match bytes {
        [piece, b'@', file, rank] => b"PNBRQ".contains(piece) && square(*file, *rank),
        [from_file, from_rank, to_file, to_rank, rest @ ..] => {
            square(*from_file, *from_rank)
                && square(*to_file, *to_rank)
                && matches!(rest, [] | [b'n' | b'b' | b'r' | b'q' | b'k'])
        }
        _ => false,
    };
    let counted = !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit());
    (shaped && counted).then(|| mv.to_string())
}

#[cfg(test)]
mod tests {
    use super::{BestMoveOptions, Strength, perft_move, prepare};

    /// A variant's moves, drops among them, replay by its own rules and go to the engine as
    /// they are.
    #[test]
    fn a_variant_game_replays_by_its_rules() {
        let moves: Vec<String> = ["e2e4", "d7d5", "e4d5", "d8d5", "P@e4"]
            .map(String::from)
            .to_vec();
        let options = BestMoveOptions {
            variant: Some(kchess_domain::variant::Variant::Crazyhouse),
            ..BestMoveOptions::default()
        };
        let max = || Strength::Level("max".into());
        let request = prepare(moves.clone(), options, max(), "").expect("a crazyhouse game");
        assert_eq!(request.moves, moves);
        assert_eq!(request.variant, Some("crazyhouse"));
        assert!(prepare(moves, BestMoveOptions::default(), max(), "").is_err());
    }

    /// The weakest levels pick from `go perft 1`'s moves: drops and Antichess's king promotions
    /// are among them.
    #[test]
    fn perft_lists_moves_drops_and_promotions() {
        assert_eq!(perft_move("e2e4: 1").as_deref(), Some("e2e4"));
        assert_eq!(perft_move("P@e3: 1").as_deref(), Some("P@e3"));
        assert_eq!(perft_move("a7a8q: 1").as_deref(), Some("a7a8q"));
        assert_eq!(perft_move("a7a8k: 1").as_deref(), Some("a7a8k"));
        for line in [
            "K@e3: 1",
            "e2e9: 1",
            "a7a8x: 1",
            "Nodes searched: 20",
            "e2e4: x",
        ] {
            assert_eq!(perft_move(line), None, "{line}");
        }
    }
}
