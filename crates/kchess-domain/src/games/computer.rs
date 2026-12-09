//! A game against the engine: its clock, the engine's replies and the cancellation of work that
//! is no longer wanted.

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use super::archive::Snapshot;
use super::session::ComputerSession;
use super::{Board, Clock, Clocking, Host, Outcome, Setup, Times};
use crate::js;
use crate::misc::constants::{EngineLevel, HistoryKind};
use crate::result::GameResult;
use crate::training::engine_levels;
use crate::variant::Variant;

/// What a computer game names the player's side.
pub const PLAYER: &str = "You";
/// Its PGN's `Event`.
pub const EVENT: &str = "Computer game (KChess)";

/// White's and Black's names in a game the player plays as `color` against `engine`.
pub fn players(color: Color, engine: &str) -> (&str, &str) {
    match color {
        Color::White => (PLAYER, engine),
        Color::Black => (engine, PLAYER),
    }
}

/// A player the computer imitates in the opening: while its position is among that player's
/// games of `database` (a player's downloaded games), the computer plays one of their moves,
/// drawn as often as they played it, and the engine takes over once it is not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Sparring {
    pub database: String,
    /// Their name in the database's games.
    pub player: String,
}

/// Who the computer's side plays as.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Opponent {
    /// The engine at its level.
    #[default]
    Engine,
    /// A downloaded player's own moves in the opening, then the engine at its level.
    Player(Sparring),
    /// People of a rating band (`human::BANDS`): the moves they play in the opening, then the
    /// kind of mistakes they make.
    People(u32),
}

impl Opponent {
    /// The opponent a saved game names: its imitated player, else its band, else the engine.
    /// A band not offered is the engine.
    fn of(sparring: Option<Sparring>, people: Option<u32>) -> Opponent {
        match (sparring, people) {
            (Some(sparring), _) => Opponent::Player(sparring),
            (None, Some(band)) if super::human::is_band(band) => Opponent::People(band),
            _ => Opponent::Engine,
        }
    }

    /// The player it imitates, if it is one.
    pub fn sparring(&self) -> Option<&Sparring> {
        match self {
            Opponent::Player(sparring) => Some(sparring),
            _ => None,
        }
    }

    /// The rating band it plays like, if it is one.
    pub fn people(&self) -> Option<u32> {
        match self {
            Opponent::People(band) => Some(*band),
            _ => None,
        }
    }
}

/// One of the imitated player's moves from `moves` (each with how often they played it), drawn
/// in proportion by `roll` in [0, 1); none when they have no move here.
pub fn pick_from_games(moves: &[(String, u64)], roll: f64) -> Option<String> {
    let total: u64 = moves.iter().map(|(_, count)| count).sum();
    if total == 0 {
        return None;
    }
    let mut target = (roll.clamp(0.0, 1.0) * total as f64) as u64;
    target = target.min(total - 1);
    for (uci, count) in moves {
        if target < *count {
            return Some(uci.clone());
        }
        target -= count;
    }
    None
}

/// The session document and the engine turn's bookkeeping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub moves: Vec<String>,
    pub ply: usize,
    pub level: String,
    #[serde(with = "crate::color::by_name")]
    #[schemars(with = "crate::color::ColorName")]
    pub color: Color,
    pub resigned: bool,
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub times: Option<Times>,
    #[serde(with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub flagged: Option<Color>,
    pub thinking: bool,
    pub epoch: u64,
    /// The player the computer imitates in the opening, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparring: Option<Sparring>,
    /// The rating band of the people the computer plays like, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<u32>,
}

/// What the game keeps beside the state: when the turn began, whether the engine may play, and
/// whether the game was closed (a closed game ignores every input).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub turn_started: f64,
    pub permitted: bool,
    pub disposed: bool,
}

impl Runtime {
    /// The runtime of a new game: the clock and availability as the host reports them now.
    pub fn start(host: &Host) -> Runtime {
        Runtime {
            turn_started: host.now,
            permitted: host.allowed,
            disposed: false,
        }
    }
}

/// A saved session: every field may be missing when it is read back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub moves: Option<Vec<String>>,
    pub ply: Option<usize>,
    pub level: Option<String>,
    #[serde(default, with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub color: Option<Color>,
    pub resigned: Option<bool>,
    pub setup: Option<Setup>,
    pub clock: Option<Clock>,
    pub times: Option<Times>,
    #[serde(default, with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub flagged: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparring: Option<Sparring>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<u32>,
}

impl State {
    /// A fresh state from a saved session.
    pub fn from_saved(saved: Saved) -> State {
        let opponent = Opponent::of(saved.sparring, saved.people);
        let mut state = State {
            moves: saved.moves.unwrap_or_default(),
            ply: saved.ply.unwrap_or(0),
            level: saved.level.unwrap_or_else(|| "club".into()),
            color: saved.color.unwrap_or(Color::White),
            resigned: saved.resigned.unwrap_or(false),
            setup: saved.setup.unwrap_or_else(Setup::standard),
            clock: saved.clock,
            times: saved.times,
            flagged: saved.flagged,
            thinking: false,
            epoch: 0,
            sparring: None,
            people: None,
        };
        state.set_opponent(opponent);
        state
    }

    /// Play as `opponent`: one of its fields names it, the other none.
    fn set_opponent(&mut self, opponent: Opponent) {
        (self.sparring, self.people) = match opponent {
            Opponent::Engine => (None, None),
            Opponent::Player(sparring) => (Some(sparring), None),
            Opponent::People(band) => (None, Some(band)),
        };
    }
}

/// What the game asks its caller to do, in order.
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Effect {
    StopEngine,
    Flagged,
    Moved {
        san: String,
        computer: bool,
    },
    /// It is the engine's turn: start a search (`search_start`).
    ComputerTurn,
    /// The engine's search failed.
    Failed,
    /// A search cancelled meanwhile failed: expected, and silent.
    #[serde(rename = "debug")]
    Cancelled,
}

/// The options of an engine search.
#[derive(Clone, Debug, Default, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SearchOptions {
    /// The start, when it is not the usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub chess960: bool,
    /// A variant not played by standard rules: Fairy-Stockfish plays it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movetime: Option<f64>,
}

/// An engine search to send; its reply must still match the epoch and move count.
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SearchRequest {
    pub epoch: u64,
    pub count: usize,
    pub moves: Vec<String>,
    pub level: String,
    pub options: SearchOptions,
}

/// Whether the player won, lost or drew.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Win,
    Loss,
    Draw,
}

/// The result from the player's side.
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Verdict {
    pub kind: Kind,
    pub title: &'static str,
    pub detail: String,
}

/// A game against the engine.
#[derive(Clone, Debug)]
pub struct ComputerGame {
    state: State,
    runtime: Runtime,
    board: Board,
    /// The line a takeback left, which Redo plays back along while the game still follows it;
    /// a new game forgets it.
    taken_back: Vec<String>,
}

impl ComputerGame {
    /// The game of a state and its runtime; an illegal setup is refused.
    pub fn new(state: State, runtime: Runtime) -> Result<ComputerGame, String> {
        let board = Board::new(state.setup.clone(), state.moves.clone())?;
        Ok(ComputerGame {
            state,
            runtime,
            board,
            taken_back: Vec::new(),
        })
    }

    /// A game from a saved session, or a new one; a session on an illegal setup is refused. It
    /// goes on from its last legal move (`Board::playable`).
    pub fn resume(saved: Option<Saved>, host: &Host) -> Result<ComputerGame, String> {
        let mut state = State::from_saved(saved.unwrap_or_default());
        let board = Board::playable(state.setup.clone(), std::mem::take(&mut state.moves))?;
        state.moves = board.moves().to_vec();
        // The move shown was among those dropped: the last one played is.
        state.ply = state.ply.min(state.moves.len());
        Ok(ComputerGame {
            state,
            runtime: Runtime::start(host),
            board,
            taken_back: Vec::new(),
        })
    }

    /// The game's start.
    pub fn setup(&self) -> &Setup {
        &self.state.setup
    }

    pub fn moves(&self) -> &[String] {
        &self.state.moves
    }

    /// The move shown: the moves before it are on the board.
    pub fn ply(&self) -> usize {
        self.state.ply.min(self.state.moves.len())
    }

    /// The player's side.
    pub fn color(&self) -> Color {
        self.state.color
    }

    /// The engine level's id.
    pub fn level(&self) -> &str {
        &self.state.level
    }

    /// The clock chosen, none when untimed.
    pub fn clock(&self) -> Option<Clock> {
        self.state.clock
    }

    pub fn timed(&self) -> bool {
        self.state.times.is_some()
    }

    pub fn thinking(&self) -> bool {
        self.state.thinking
    }

    pub fn flagged(&self) -> bool {
        self.state.flagged.is_some()
    }

    /// The result once the game has ended.
    pub fn outcome(&self) -> Option<Outcome> {
        Outcome::of(self.over(), self.winner())
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Show the position after `ply` moves (at most every move).
    pub fn show_ply(&mut self, ply: usize) {
        self.state.ply = ply.min(self.state.moves.len());
    }

    /// Play `color` from the next game on.
    pub fn set_color(&mut self, color: Color) {
        self.state.color = color;
    }

    /// Play at `level` from the next search on.
    pub fn set_level(&mut self, level: &str) {
        self.state.level = level.to_string();
    }

    /// Who the computer's side plays as.
    pub fn opponent(&self) -> Opponent {
        Opponent::of(self.state.sparring.clone(), self.state.people)
    }

    /// Play as `opponent` from now on.
    pub fn set_opponent(&mut self, opponent: Opponent) {
        self.state.set_opponent(opponent);
    }

    /// What the computer's side is called: the engine at its level, as the player it imitates
    /// when it imitates one ("Stockfish (Club Player) as Carlsen"), or the people it plays like
    /// ("Players rated 1600").
    pub(crate) fn engine_name(&self) -> Result<String, String> {
        if let Some(band) = self.state.people {
            return Ok(super::human::name(band));
        }
        let engine = format!("Stockfish ({})", level_info(&self.state.level)?.label);
        Ok(match &self.state.sparring {
            Some(sparring) => format!("{engine} as {}", sparring.player),
            None => engine,
        })
    }

    fn set_board(&mut self, board: Board) {
        self.state.moves = board.moves().to_vec();
        self.board = board;
    }

    /// Resigned, flagged, the position ended, or a draw reached.
    pub fn over(&self) -> bool {
        self.state.resigned
            || self.state.flagged.is_some()
            || self.board.info().end
            || self.board.draw().is_some()
    }

    /// A clock is set, both sides have moved and the game goes on.
    pub fn running(&self) -> bool {
        self.runtime.permitted
            && self.state.times.is_some()
            && !self.over()
            && self.state.moves.len() >= 2
    }

    fn clocking(&self) -> Clocking {
        Clocking {
            times: self.state.times,
            turn_started: self.runtime.turn_started,
            running: self.running(),
            turn: self.board.turn(),
        }
    }

    /// A side's clock in milliseconds at `at`.
    pub fn remaining(&self, color: Color, at: f64) -> f64 {
        self.clocking().remaining(color, at)
    }

    /// The repetition or fifty-move draw reached, if any.
    pub fn draw(&self) -> Option<&str> {
        self.board.draw()
    }

    /// The side that won, or none for a draw or a game going on.
    pub fn winner(&self) -> Option<Color> {
        if !self.over() {
            return None;
        }
        if self.state.resigned {
            return Some(!self.state.color);
        }
        match self.state.flagged {
            Some(flagged) => self.board.timeout_winner(flagged),
            None => self.board.outcome_winner(),
        }
    }

    /// The result from the player's side, once the game is over.
    pub fn result(&self) -> Option<Verdict> {
        if !self.over() {
            return None;
        }
        if self.state.resigned {
            return Some(Verdict {
                kind: Kind::Loss,
                title: "Stockfish won",
                detail: "You resigned".into(),
            });
        }
        let winner = self.winner();
        let won = winner == Some(self.state.color);
        let detail = if self.state.flagged.is_some() {
            if winner.is_none() {
                "Time ran out, but mate was impossible"
            } else if won {
                "Stockfish ran out of time"
            } else {
                "You ran out of time"
            }
            .to_string()
        } else {
            self.board
                .end()
                .map_or("Game over", |end| end.reason.as_str())
                .to_string()
        };
        let (kind, title) = if winner.is_none() {
            (Kind::Draw, "Draw")
        } else if won {
            (Kind::Win, "You won")
        } else {
            (Kind::Loss, "Stockfish won")
        };
        Some(Verdict {
            kind,
            title,
            detail,
        })
    }

    /// Stop the engine and invalidate any reply it may still send.
    fn cancel(&mut self, fx: &mut Vec<Effect>) {
        self.state.epoch += 1;
        self.state.thinking = false;
        fx.push(Effect::StopEngine);
    }

    fn expire_into(&mut self, at: f64, fx: &mut Vec<Effect>) -> bool {
        let Some(turn) = self.clocking().out_of_time(at) else {
            return false;
        };
        if let Some(times) = self.state.times.as_mut() {
            times.set(turn, 0.0);
        }
        self.state.flagged = Some(turn);
        self.cancel(fx);
        fx.push(Effect::Flagged);
        true
    }

    /// Flag the side on the clock when its time is up at `at`.
    pub fn expire(&mut self, at: f64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.expire_into(at, &mut fx);
        fx
    }

    /// Play a legal move, charge the clock and report it.
    fn commit(&mut self, uci: &str, at: f64, computer: bool, fx: &mut Vec<Effect>) -> bool {
        let Some((board, san)) = self.board.with_move(uci) else {
            return false;
        };
        let mover = self.board.turn();
        let increment = if self.state.moves.len() >= 2 {
            self.state.clock.map_or(0.0, |clock| clock.increment) * 1000.0
        } else {
            0.0
        };
        if let Some(times) = self.clocking().charged(mover, at, increment) {
            self.state.times = Some(times);
        }
        self.runtime.turn_started = at;
        self.set_board(board);
        self.state.ply = self.state.moves.len();
        fx.push(Effect::Moved { san, computer });
        true
    }

    /// The player's move, when it is theirs to make: whether it was played.
    pub fn play(&mut self, uci: &str, host: &Host) -> (bool, Vec<Effect>) {
        let mut fx = Vec::new();
        if self.runtime.disposed || !host.allowed || !host.ready {
            return (false, fx);
        }
        if self.state.ply != self.state.moves.len()
            || self.over()
            || self.state.thinking
            || self.board.turn() != self.state.color
        {
            return (false, fx);
        }
        let at = host.now;
        if self.expire_into(at, &mut fx) || !self.commit(uci, at, false, &mut fx) {
            return (false, fx);
        }
        fx.push(Effect::ComputerTurn);
        (true, fx)
    }

    /// The start of an engine turn, when one is due: the request to send.
    pub fn search_start(&mut self, host: &Host) -> Result<Option<SearchRequest>, String> {
        if self.runtime.disposed || self.state.thinking {
            return Ok(None);
        }
        if self.board.turn() == self.state.color || self.over() {
            return Ok(None);
        }
        if !host.ready || !host.allowed {
            return Ok(None);
        }
        self.state.thinking = true;
        let left = self.remaining(self.board.turn(), host.now);
        let movetime = match self.state.times {
            Some(_) => {
                // People think for their band's time, the engine for its level's.
                let time = match self.state.people {
                    Some(band) => super::human::movetime(band) as f64,
                    None => level_info(&self.state.level)?.time,
                };
                let increment = self.state.clock.map_or(0.0, |clock| clock.increment);
                let budget = (left / 30.0 + increment * 800.0).floor();
                Some(50.0_f64.max(5000.0_f64.min(time).min(budget)))
            }
            None => None,
        };
        let setup = &self.state.setup;
        let options = SearchOptions {
            fen: (!setup.is_standard_start()).then(|| setup.fen.clone()),
            chess960: setup.variant == Variant::Chess960,
            variant: (!setup.variant.standard_rules()).then_some(setup.variant),
            movetime,
        };
        Ok(Some(SearchRequest {
            epoch: self.state.epoch,
            count: self.state.moves.len(),
            moves: self.state.moves.clone(),
            level: self.state.level.clone(),
            options,
        }))
    }

    /// The engine's reply to the search of `epoch` at `count` moves, if it is still wanted: the
    /// move is played (or the clock flags). The search goes on until `search_end`.
    pub fn reply(&mut self, epoch: u64, count: usize, reply: &str, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed
            || epoch != self.state.epoch
            || count != self.state.moves.len()
            || self.over()
            || !host.allowed
        {
            return fx;
        }
        let at = host.now;
        if !self.expire_into(at, &mut fx) {
            self.commit(reply, at, true, &mut fx);
        }
        fx
    }

    /// The engine's reply to `request`, which ends its search.
    pub fn search_reply(
        &mut self,
        request: &SearchRequest,
        reply: &str,
        host: &Host,
    ) -> Vec<Effect> {
        let effects = self.reply(request.epoch, request.count, reply, host);
        self.search_end(request.epoch);
        effects
    }

    /// The search of `epoch` failed: reported unless it was cancelled meanwhile.
    pub fn failure(&self, epoch: u64) -> Effect {
        if epoch == self.state.epoch && !self.runtime.disposed {
            Effect::Failed
        } else {
            Effect::Cancelled
        }
    }

    /// The search of `request` failed, which ends it: `Failed` unless it was cancelled
    /// meanwhile.
    pub fn search_failed(&mut self, request: &SearchRequest) -> Vec<Effect> {
        let effect = self.failure(request.epoch);
        self.search_end(request.epoch);
        vec![effect]
    }

    /// The end of the search of `epoch`, however it finished.
    pub fn search_end(&mut self, epoch: u64) {
        if epoch == self.state.epoch {
            self.state.thinking = false;
        }
    }

    /// A new game; `setup` and `clock` default to the current game's. An illegal setup or clock
    /// is refused.
    pub fn start(
        &mut self,
        setup: Option<Setup>,
        clock: Option<Option<Clock>>,
        host: &Host,
    ) -> Result<Vec<Effect>, String> {
        let setup = setup.unwrap_or_else(|| self.state.setup.clone());
        let clock = clock.unwrap_or(self.state.clock);
        let clock = clock.map(Clock::checked).transpose()?;
        let mut fx = Vec::new();
        if self.runtime.disposed {
            return Ok(fx);
        }
        let board = Board::new(setup.clone(), Vec::new())?;
        self.cancel(&mut fx);
        self.state.setup = setup;
        self.state.clock = clock;
        self.set_board(board);
        self.taken_back.clear();
        self.state.ply = 0;
        self.state.resigned = false;
        self.state.flagged = None;
        self.state.times = clock.map(|clock| {
            let ms = clock.minutes * 60000.0;
            Times {
                white: ms,
                black: ms,
            }
        });
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        Ok(fx)
    }

    /// Undo back to the player's last turn. A time-out is final: undoing it left the flagged
    /// side on 0 ms, to lose on time again on its next move.
    pub fn takeback(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed || self.state.moves.is_empty() || self.state.flagged.is_some() {
            return fx;
        }
        self.cancel(&mut fx);
        self.state.resigned = false;
        self.state.flagged = None;
        if !self.taken_back.starts_with(&self.state.moves) {
            self.taken_back = self.state.moves.clone();
        }
        // The last position before the latest move with the player to move, else the start.
        let kept = (1..self.state.moves.len())
            .rev()
            .find(|&kept| self.board.turn_after(kept) == self.state.color)
            .unwrap_or(0);
        let moves = self.state.moves[..kept].to_vec();
        if let Ok(board) = Board::new(self.state.setup.clone(), moves) {
            self.set_board(board);
        }
        self.state.ply = self.state.moves.len();
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        fx
    }

    /// Whether moves taken back can be played again: the game still follows the line they
    /// were taken back from.
    pub fn can_redo(&self) -> bool {
        !self.runtime.disposed
            && !self.over()
            && self.taken_back.len() > self.state.moves.len()
            && self.taken_back.starts_with(&self.state.moves)
    }

    /// Play the moves of the latest takeback again, up to the player's next turn; the clocks
    /// stay as the takeback left them. The computer is asked again if it is its turn.
    pub fn redo(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if !self.can_redo() {
            return fx;
        }
        let from = self.state.moves.len();
        let Ok(line) = Board::new(self.state.setup.clone(), self.taken_back.clone()) else {
            self.taken_back.clear();
            return fx;
        };
        let to = (from + 1..self.taken_back.len())
            .find(|&ply| line.turn_after(ply) == self.state.color)
            .unwrap_or(self.taken_back.len());
        let Ok(board) = Board::new(self.state.setup.clone(), self.taken_back[..to].to_vec()) else {
            return fx;
        };
        self.cancel(&mut fx);
        self.set_board(board);
        self.state.ply = self.state.moves.len();
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        fx
    }

    pub fn resign(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed || self.state.moves.is_empty() || self.over() {
            return fx;
        }
        self.cancel(&mut fx);
        self.state.resigned = true;
        self.state.ply = self.state.moves.len();
        fx
    }

    /// Assistance was allowed or stopped: freeze the clocks and cancel the engine when it stops.
    pub fn availability_changed(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        let permitted = host.allowed;
        let at = host.now;
        if self.runtime.permitted && !permitted {
            if self.state.times.is_some() {
                self.state.times = Some(self.clocking().times_at(at));
            }
            self.cancel(&mut fx);
        }
        if permitted != self.runtime.permitted {
            self.runtime.turn_started = at;
        }
        self.runtime.permitted = permitted;
        fx
    }

    /// The session to save, with each side's remaining time at `at`.
    pub fn snapshot(&self, at: f64) -> Saved {
        Saved {
            moves: Some(self.state.moves.clone()),
            ply: Some(self.state.ply),
            level: Some(self.state.level.clone()),
            color: Some(self.state.color),
            resigned: Some(self.state.resigned),
            setup: Some(self.state.setup.clone()),
            clock: self.state.clock,
            times: self.state.times.map(|_| self.clocking().times_at(at)),
            flagged: self.state.flagged,
            sparring: self.state.sparring.clone(),
            people: self.state.people,
        }
    }

    /// The session to save, as the library keeps it; a level it does not know is saved as `club`,
    /// the level it is played at.
    pub fn session(&self, at: f64) -> ComputerSession {
        ComputerSession {
            moves: self.state.moves.clone(),
            ply: self.state.ply,
            level: EngineLevel::from_key(&self.state.level).unwrap_or(EngineLevel::Club),
            color: self.state.color,
            resigned: self.state.resigned,
            setup: self.state.setup.clone(),
            clock: self.state.clock,
            times: self.state.times.map(|_| self.clocking().times_at(at)),
            flagged: self.state.flagged,
            sparring: self.state.sparring.clone(),
            people: self.state.people,
        }
    }

    /// The game as the archive stores it.
    pub fn archive_snapshot(&self) -> Result<Snapshot, String> {
        let engine = self.engine_name()?;
        let (white, black) = players(self.state.color, &engine);
        let (white, black) = (white.to_string(), black.to_string());
        let reason = self
            .result()
            .map_or_else(|| "In progress".to_string(), |verdict| verdict.detail);
        let time_control = match self.state.clock {
            Some(clock) => format!(
                "{}+{}",
                js::number_to_string(clock.minutes * 60.0),
                js::number_to_string(clock.increment)
            ),
            None => "-".to_string(),
        };
        Ok(Snapshot {
            source: HistoryKind::Computer,
            setup: self.state.setup.clone(),
            moves: self.state.moves.clone(),
            white,
            black,
            result: GameResult::from(self.outcome()),
            reason,
            time_control,
            clock_summary: None,
        })
    }
}

/// The ladder entry for an engine level; an error for an unknown one.
fn level_info(level: &str) -> Result<&'static engine_levels::EngineLevelInfo, String> {
    engine_levels::info(level).ok_or_else(|| format!("unknown engine level {level}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn host(now: f64) -> Host {
        Host {
            now,
            allowed: true,
            ready: true,
        }
    }

    fn one_minute() -> Option<Option<Clock>> {
        Some(Some(Clock {
            minutes: 1.,
            increment: 0.,
        }))
    }

    #[test]
    fn a_move_hands_the_turn_to_the_engine_and_its_reply_is_played() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        let (played, effects) = game.play("e2e4", &host(10.));
        assert!(played);
        assert!(effects.contains(&Effect::ComputerTurn), "{effects:?}");
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Moved { san, computer: false } if san == "e4"))
        );
        let request = game.search_start(&host(20.)).unwrap().expect("a search");
        assert_eq!(request.moves, vec!["e2e4"]);
        assert!(game.thinking());
        // A second start while it searches sends nothing.
        assert!(game.search_start(&host(21.)).unwrap().is_none());
        let effects = game.search_reply(&request, "e7e5", &host(30.));
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Moved { san, computer: true } if san == "e5"))
        );
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        assert!(!game.thinking());
    }

    /// Taking back after the player's flag fell left their clock at 0 ms: the game went on and
    /// they lost on time again with their next move. As on Lichess, a time-out is final.
    #[test]
    fn a_time_out_is_not_taken_back() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.start(None, one_minute(), &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        let request = game.search_start(&host(2.)).unwrap().expect("a search");
        game.search_reply(&request, "e7e5", &host(3.));
        game.expire(200_000.);
        assert!(game.flagged());
        game.takeback(&host(200_001.));
        assert!(game.flagged());
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
    }

    /// Another variant's game is played by its rules and searched in it: a drop is a move, and
    /// the engine is told the variant (Fairy-Stockfish plays it) and the start.
    #[test]
    fn a_crazyhouse_game_searches_in_its_variant() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
        let setup = Setup {
            variant: Variant::Crazyhouse,
            fen: start.into(),
        };
        game.start(Some(setup), None, &host(0.)).unwrap();
        for (ply, mv) in ["e2e4", "d7d5", "e4d5", "d8d5"].iter().enumerate() {
            if ply % 2 == 0 {
                assert!(game.play(mv, &host(1.)).0, "{mv}");
            } else {
                let request = game.search_start(&host(2.)).unwrap().expect("a search");
                assert_eq!(request.options.variant, Some(Variant::Crazyhouse));
                assert_eq!(request.options.fen.as_deref(), Some(start));
                game.search_reply(&request, mv, &host(3.));
            }
        }
        assert!(game.play("P@e3", &host(4.)).0);
        let request = game.search_start(&host(5.)).unwrap().expect("a search");
        assert_eq!(request.moves, ["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"]);
        assert_eq!(json!(request.options)["chess960"], Value::Null);
    }

    /// The engine's clock runs out on its turn: the engine stops, its flag falls and the player
    /// wins; the views report it all.
    #[test]
    fn the_engines_flag_falls_on_its_turn() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.start(None, one_minute(), &host(0.)).unwrap();
        // Each side's first move is free.
        assert!(game.play("e2e4", &host(0.)).0);
        let request = game.search_start(&host(0.)).unwrap().unwrap();
        game.search_reply(&request, "e7e5", &host(500.));
        assert_eq!(game.remaining(Color::White, 500.), 60_000.);
        assert!(game.play("d2d4", &host(1_000.)).0);
        assert_eq!(game.remaining(Color::White, 1_000.), 59_500.);
        assert_eq!(game.remaining(Color::Black, 31_000.), 30_000.);
        assert!(game.expire(30_000.).is_empty());
        assert!(!game.over());
        assert_eq!(game.result(), None);

        let effects = game.expire(61_000.);
        assert_eq!(effects, [Effect::StopEngine, Effect::Flagged]);
        assert!(game.over());
        assert_eq!(game.result().unwrap().kind, Kind::Win);
        let snapshot = json!(game.snapshot(61_000.));
        assert_eq!(snapshot["flagged"], "black");
        assert_eq!(snapshot["moves"], json!(["e2e4", "e7e5", "d2d4"]));
        let archived = json!(game.archive_snapshot().unwrap());
        assert_eq!(archived["result"], "1-0");
        assert_eq!(archived["timeControl"], "60+0");
    }

    /// A finished computer game is written with its winner, not as a draw: its result view is
    /// the player's win or loss and names no winner. The tag matches its history entry's.
    #[test]
    fn a_resigned_computer_game_is_a_loss_for_the_player() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        assert_eq!(GameResult::from(game.outcome()).as_str(), "*");
        assert!(game.play("e2e4", &host(1.)).0);
        game.resign();
        assert_eq!(game.outcome(), Some(Outcome::Wins(Color::Black)));
        assert_eq!(
            GameResult::from(game.outcome()),
            game.archive_snapshot().unwrap().result
        );
        game.set_color(Color::Black);
        game.start(None, None, &host(4.)).unwrap();
        let request = game
            .search_start(&host(5.))
            .unwrap()
            .expect("White's search");
        game.search_reply(&request, "e2e4", &host(6.));
        game.resign();
        assert_eq!(GameResult::from(game.outcome()).as_str(), "1-0");
    }

    /// Assistance stopping mid-search cancels the engine.
    #[test]
    fn losing_permission_stops_the_engine() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        game.search_start(&host(2.)).unwrap().unwrap();
        let effects = game.availability_changed(&Host {
            now: 3.,
            allowed: false,
            ready: true,
        });
        assert_eq!(effects, [Effect::StopEngine]);
        assert!(!game.thinking());
    }

    /// A failed search is reported, and one cancelled meanwhile is not.
    #[test]
    fn a_failed_search_is_reported_unless_it_was_cancelled() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        let request = game.search_start(&host(2.)).unwrap().unwrap();
        assert_eq!(game.search_failed(&request), [Effect::Failed]);
        assert!(!game.thinking());
        let request = game.search_start(&host(4.)).unwrap().unwrap();
        game.takeback(&host(5.));
        assert_eq!(game.search_failed(&request), [Effect::Cancelled]);
    }

    /// A session as the library stores it today reads back exactly: the sides stay named
    /// `white` and `black`, a missing flag stays missing, and a saved game writes the same shape.
    #[test]
    fn a_stored_session_reads_and_writes_as_before() {
        let stored = json!({
            "version": 2,
            "moves": ["e2e4", "e7e5"],
            "ply": 2,
            "level": "club",
            "color": "black",
            "resigned": false,
            "setup": { "variant": "standard", "fen": crate::rules::INITIAL_FEN },
            "clock": { "minutes": 3.0, "increment": 2.0 },
            "times": { "white": 170000.0, "black": 175000.0 },
            "flagged": null,
        });
        let game = ComputerGame::resume(
            Some(serde_json::from_value(stored.clone()).unwrap()),
            &host(0.),
        )
        .unwrap();
        assert_eq!(game.color(), Color::Black);
        assert!(!game.flagged());
        let mut written = json!(game.snapshot(0.));
        assert_eq!(written["color"], "black");
        assert_eq!(written["flagged"], Value::Null);
        written["version"] = json!(2);
        assert_eq!(written, stored);
        let flagged = json!({ "color": "white", "flagged": "white", "moves": ["e2e4"] });
        let game = ComputerGame::resume(Some(serde_json::from_value(flagged).unwrap()), &host(0.))
            .unwrap();
        assert_eq!(json!(game.snapshot(0.))["flagged"], "white");
    }

    /// A saved game holding a move the rules refuse goes on from the last legal move. The moves
    /// from that one were kept and never played, so every later move was refused too, yours and
    /// the engine's, and the engine was asked about moves it could not play.
    #[test]
    fn a_saved_game_goes_on_from_its_last_legal_move() {
        let saved = Saved {
            moves: Some(["e2e4", "e7e5", "e2e5", "g1f3"].map(String::from).to_vec()),
            ply: Some(4),
            ..Saved::default()
        };
        let mut game = ComputerGame::resume(Some(saved), &host(0.)).unwrap();
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        assert_eq!(game.ply(), 2);
        let (played, _) = game.play("g1f3", &host(1.));
        assert!(played, "your move is played");
        let request = game.search_start(&host(2.)).unwrap().expect("a search");
        assert_eq!(request.moves, ["e2e4", "e7e5", "g1f3"]);
        game.search_reply(&request, "b8c6", &host(3.));
        assert_eq!(game.board().sans(), ["e4", "e5", "Nf3", "Nc6"]);
    }

    /// A game of `moves` from the usual start with the player on `color`.
    fn game_of(moves: &[&str], color: Color) -> ComputerGame {
        let state = State {
            moves: moves.iter().map(|m| m.to_string()).collect(),
            ply: moves.len(),
            color,
            ..State::from_saved(Saved::default())
        };
        ComputerGame::new(state, Runtime::start(&host(0.))).unwrap()
    }

    /// A takeback goes back to the player's last turn: past the engine's reply and the player's
    /// own move, to the start when that was the player's only one.
    #[test]
    fn a_takeback_returns_to_the_players_last_turn() {
        let table: [(&[&str], Color, &[&str]); 4] = [
            (&["e2e4"], Color::White, &[]),
            (&["e2e4", "e7e5"], Color::White, &[]),
            (
                &["e2e4", "e7e5", "g1f3", "b8c6"],
                Color::White,
                &["e2e4", "e7e5"],
            ),
            (&["e2e4", "e7e5", "g1f3"], Color::Black, &["e2e4"]),
        ];
        for (moves, color, kept) in table {
            let mut game = game_of(moves, color);
            assert_eq!(
                game.takeback(&host(1.)),
                [Effect::StopEngine, Effect::ComputerTurn]
            );
            assert_eq!(game.moves(), kept, "{moves:?} as {color:?}");
            assert_eq!(game.ply(), kept.len());
        }
    }

    /// Redo plays a takeback's moves again, to the player's next turn each time, while the
    /// game follows the line taken back; a new move leaves it.
    #[test]
    fn a_takeback_is_redone_along_its_line() {
        let mut game = game_of(&["e2e4", "e7e5", "g1f3", "b8c6"], Color::White);
        assert!(!game.can_redo());
        game.takeback(&host(1.));
        game.takeback(&host(2.));
        assert_eq!(game.moves(), [] as [&str; 0]);
        assert_eq!(
            game.redo(&host(3.)),
            [Effect::StopEngine, Effect::ComputerTurn]
        );
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        game.redo(&host(4.));
        assert_eq!(game.moves(), ["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert!(!game.can_redo());
        game.takeback(&host(5.));
        assert!(game.can_redo());
        game.play("d2d4", &host(6.));
        assert!(!game.can_redo());
        assert_eq!(game.redo(&host(7.)), []);
    }

    /// What the views read: the move shown, the level, the clock and whether it runs.
    #[test]
    fn a_game_reports_its_ply_level_and_clock() {
        let mut game = game_of(&["e2e4", "e7e5", "g1f3"], Color::White);
        assert_eq!(game.ply(), 3);
        game.show_ply(2);
        assert_eq!(game.ply(), 2);
        game.show_ply(9);
        assert_eq!(game.ply(), 3);
        assert_eq!(game.level(), "club");
        let level = &engine_levels::ladder()[0].id;
        game.set_level(level);
        assert_eq!(game.level(), level);
        assert_eq!(game.clock(), None);
        assert!(!game.timed());
        let clock = Clock {
            minutes: 3.,
            increment: 2.,
        };
        game.start(None, Some(Some(clock)), &host(0.)).unwrap();
        assert_eq!(game.clock(), Some(clock));
        assert!(game.timed());
        assert_eq!(game.draw(), None);
    }

    /// Each way a game ends on its own ends it: mate, and a draw by repetition.
    #[test]
    fn mate_and_repetition_end_the_game() {
        let mate = game_of(&["f2f3", "e7e5", "g2g4", "d8h4"], Color::White);
        assert!(mate.over());
        assert_eq!(mate.draw(), None);
        assert_eq!(mate.result().unwrap().kind, Kind::Loss);
        let shuffle = ["g1f3", "g8f6", "f3g1", "f6g8"].repeat(2);
        let repeated = game_of(&shuffle, Color::White);
        assert!(repeated.draw().is_some());
        assert!(!repeated.board().info().end);
        assert!(repeated.over());
        assert_eq!(repeated.result().unwrap().kind, Kind::Draw);
    }

    /// The player moves only when every condition holds; each one alone refuses the move.
    #[test]
    fn a_move_is_refused_unless_it_is_the_players_turn_to_make() {
        let played = |game: &mut ComputerGame, host: Host| game.play("g1f3", &host).0;
        let fresh = || game_of(&["e2e4", "e7e5"], Color::White);
        assert!(played(&mut fresh(), host(1.)));

        let mut disposed = fresh();
        disposed.runtime.disposed = true;
        assert!(!played(&mut disposed, host(1.)));
        let refused = Host {
            allowed: false,
            ..host(1.)
        };
        assert!(!played(&mut fresh(), refused));
        let busy = Host {
            ready: false,
            ..host(1.)
        };
        assert!(!played(&mut fresh(), busy));
        let mut looking_back = fresh();
        looking_back.show_ply(1);
        assert!(!played(&mut looking_back, host(1.)));
        let mut thinking = fresh();
        thinking.state.thinking = true;
        assert!(!played(&mut thinking, host(1.)));
        let mut black = game_of(&["e2e4", "e7e5"], Color::Black);
        assert!(!played(&mut black, host(1.)));
        let mut resigned = fresh();
        resigned.resign();
        assert!(!played(&mut resigned, host(1.)));
    }

    /// The engine searches only on its turn in a game going on, ready and allowed, and not
    /// already searching; each condition alone holds the search back.
    #[test]
    fn a_search_starts_only_when_due() {
        let fresh = || game_of(&["e2e4"], Color::White);
        let starts =
            |game: &mut ComputerGame, host: Host| game.search_start(&host).unwrap().is_some();
        assert!(starts(&mut fresh(), host(1.)));

        let mut disposed = fresh();
        disposed.runtime.disposed = true;
        assert!(!starts(&mut disposed, host(1.)));
        let mut thinking = fresh();
        thinking.state.thinking = true;
        assert!(!starts(&mut thinking, host(1.)));
        assert!(!starts(&mut game_of(&["e2e4"], Color::Black), host(1.)));
        let mut resigned = fresh();
        resigned.state.resigned = true;
        assert!(!starts(&mut resigned, host(1.)));
        let not_ready = Host {
            ready: false,
            ..host(1.)
        };
        assert!(!starts(&mut fresh(), not_ready));
        let refused = Host {
            allowed: false,
            ..host(1.)
        };
        assert!(!starts(&mut fresh(), refused));
    }

    /// The engine's reply is played only while it is still wanted; each stale condition alone
    /// drops it.
    #[test]
    fn a_reply_is_played_only_while_wanted() {
        let searching = || {
            let mut game = game_of(&["e2e4"], Color::White);
            let request = game.search_start(&host(1.)).unwrap().unwrap();
            (game, request)
        };
        let played = |game: &mut ComputerGame, epoch: u64, count: usize, host: Host| {
            game.reply(epoch, count, "e7e5", &host);
            game.moves().len() == 2
        };
        let (mut game, request) = searching();
        assert!(played(&mut game, request.epoch, request.count, host(2.)));

        let (mut game, request) = searching();
        game.runtime.disposed = true;
        assert!(!played(&mut game, request.epoch, request.count, host(2.)));
        let (mut game, request) = searching();
        assert!(!played(
            &mut game,
            request.epoch + 1,
            request.count,
            host(2.)
        ));
        let (mut game, request) = searching();
        assert!(!played(
            &mut game,
            request.epoch,
            request.count + 1,
            host(2.)
        ));
        let (mut game, request) = searching();
        game.state.resigned = true;
        assert!(!played(&mut game, request.epoch, request.count, host(2.)));
        let (mut game, request) = searching();
        let refused = Host {
            allowed: false,
            ..host(2.)
        };
        assert!(!played(&mut game, request.epoch, request.count, refused));
    }

    #[test]
    fn a_move_is_drawn_from_the_players_games_as_often_as_they_played_it() {
        let moves = vec![("e2e4".to_string(), 3), ("d2d4".to_string(), 1)];
        assert_eq!(pick_from_games(&moves, 0.0).as_deref(), Some("e2e4"));
        assert_eq!(pick_from_games(&moves, 0.74).as_deref(), Some("e2e4"));
        assert_eq!(pick_from_games(&moves, 0.75).as_deref(), Some("d2d4"));
        // A roll at or past 1 still draws a move they played.
        assert_eq!(pick_from_games(&moves, 1.0).as_deref(), Some("d2d4"));
        // A move they never played is never drawn, nor anything when they have none here.
        let never = vec![("g1f3".to_string(), 0), ("c2c4".to_string(), 2)];
        assert_eq!(pick_from_games(&never, 0.0).as_deref(), Some("c2c4"));
        assert_eq!(pick_from_games(&[], 0.5), None);
        assert_eq!(pick_from_games(&[("e2e4".to_string(), 0)], 0.5), None);
    }

    #[test]
    fn the_imitated_player_is_kept_with_the_game_and_names_the_computer() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        assert_eq!(game.opponent(), Opponent::Engine);
        assert_eq!(game.engine_name().unwrap(), "Stockfish (Club Player)");
        let sparring = Sparring {
            database: "player-lichess-carlsen".into(),
            player: "Carlsen".into(),
        };
        game.set_opponent(Opponent::Player(sparring.clone()));
        assert_eq!(
            game.engine_name().unwrap(),
            "Stockfish (Club Player) as Carlsen"
        );
        // A saved game comes back with the player it imitated, through the library's session.
        let session = game.session(0.);
        assert_eq!(session.sparring.as_ref(), Some(&sparring));
        assert_eq!(session.people, None);
        let resumed = ComputerGame::resume(Some(session.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Player(sparring));
        // A game without one saves none, as before.
        game.set_opponent(Opponent::Engine);
        let plain = serde_json::to_value(game.session(0.)).unwrap();
        assert!(plain.get("sparring").is_none(), "{plain}");
        assert!(plain.get("people").is_none(), "{plain}");
    }

    /// Playing like people rated 1600 is saved with the game, names the computer, and thinks
    /// for its band's time on the clock; a session saved before bands, with a `sparring`, still
    /// reads.
    #[test]
    fn people_of_a_band_are_kept_with_the_game_and_name_the_computer() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.set_opponent(Opponent::People(1600));
        assert_eq!(game.engine_name().unwrap(), "Players rated 1600");
        let session = game.session(0.);
        assert_eq!(
            (session.people, session.sparring.as_ref()),
            (Some(1600), None)
        );
        let text = serde_json::to_value(&session).unwrap();
        let read: ComputerSession = serde_json::from_value(text).unwrap();
        let resumed = ComputerGame::resume(Some(read.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::People(1600));
        assert_eq!(
            resumed.archive_snapshot().unwrap().black,
            "Players rated 1600"
        );
        // Picking a player after a band forgets the band.
        let sparring = Sparring {
            database: "player-lichess-carlsen".into(),
            player: "Carlsen".into(),
        };
        game.set_opponent(Opponent::Player(sparring.clone()));
        assert_eq!(game.state().people, None);
        // A session from before bands: its `sparring` reads as it did.
        let mut old =
            serde_json::to_value(ComputerGame::resume(None, &host(0.)).unwrap().session(0.))
                .unwrap();
        old["sparring"] = serde_json::to_value(&sparring).unwrap();
        let read: ComputerSession = serde_json::from_value(old).unwrap();
        let resumed = ComputerGame::resume(Some(read.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Player(sparring));
        // A band not offered plays as the engine.
        let odd = Saved {
            people: Some(1500),
            ..Saved::default()
        };
        let resumed = ComputerGame::resume(Some(odd), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Engine);
    }
}
