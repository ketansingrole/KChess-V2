//! Practice with the computer: from any position, a game against the engine at full strength in
//! which each of the player's moves is rated as it is played, a hint names the engine's move, and
//! a move that went wrong can be taken back.
//!
//! The game itself is the computer game's (`computer::ComputerGame`): its start (a root FEN and
//! the moves since, so repetitions count), its turns, its epochs and its takeback. Beside it the
//! practice looks at each position the player is to move in (`Kind::Look`): the engine's best
//! move there is the hint, and its score the bar the player's move is rated against. The engine's
//! reply (`Kind::Reply`) scores the position after the player's move, which rates it
//! (`guess::flaw`, Lichess's thresholds, as reviews and Guess the Move judge moves).
//!
//! One search runs at a time: the frontend asks `next` for the search to send after every
//! change, answers it with `answer` or `failed`, and stops the engine on `Effect::StopEngine`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use super::computer::{ComputerGame, Effect, Runtime, SearchOptions, State};
use super::{Board, Host};
use crate::training::guess::{self, Eval, Flaw};
use crate::variant::{Setup, Variant};

/// How long the engine thinks over each position, its look and its reply alike.
pub(crate) const MOVETIME: f64 = 1000.;

/// Centipawns a move may lose against the engine's best and still be rated best.
const BEST_LOSS: u32 = 20;

/// How good a move was, against the engine's best.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Rating {
    Best,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl Rating {
    pub fn label(self) -> &'static str {
        match self {
            Rating::Best => "Best move",
            Rating::Good => "Good move",
            Rating::Inaccuracy => "Inaccuracy",
            Rating::Mistake => "Mistake",
            Rating::Blunder => "Blunder",
        }
    }

    /// The review's name for it (`classification_look`).
    pub fn classification(self) -> &'static str {
        match self {
            Rating::Best => "best",
            Rating::Good => "good",
            Rating::Inaccuracy => "inaccuracy",
            Rating::Mistake => "mistake",
            Rating::Blunder => "blunder",
        }
    }

    /// A mistake or a blunder: worth taking back.
    pub fn went_wrong(self) -> bool {
        matches!(self, Rating::Mistake | Rating::Blunder)
    }
}

/// The rating of `played`, which leaves the position at `after` where the engine's `best_move`
/// keeps `best`, both from the mover's side.
pub(crate) fn rate(played: &str, best_move: &str, best: Eval, after: Eval) -> Rating {
    if played == best_move {
        return Rating::Best;
    }
    match guess::flaw(best, after) {
        Some(Flaw::Blunder) => Rating::Blunder,
        Some(Flaw::Mistake) => Rating::Mistake,
        Some(Flaw::Inaccuracy) => Rating::Inaccuracy,
        None if guess::loss(best, after) <= BEST_LOSS => Rating::Best,
        None => Rating::Good,
    }
}

/// What a search is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The position the player is to move in: its best move and score.
    Look,
    /// The engine's move, after the player's.
    Reply,
}

/// A search to send: the engine's best line (`bestLine`) after `moves` from the options' start.
/// Its answer counts only while the practice still wants it.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub kind: Kind,
    pub epoch: u64,
    pub moves: Vec<String>,
    pub options: SearchOptions,
}

/// The engine's best move from a position, and its score for the side to move.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub uci: String,
    pub score: Option<Eval>,
}

/// A game against the engine from a position, rated move by move.
#[derive(Clone, Debug)]
pub struct Practice {
    game: ComputerGame,
    /// The moves before practice started: they are the position's history, never taken back.
    start: usize,
    /// The engine's line from each position the player was to move in, by the moves before it.
    looked: BTreeMap<usize, Line>,
    /// The player's moves rated, by their index in the moves.
    ratings: BTreeMap<usize, Rating>,
    /// What the player's moves left, from the player's side, by their index: waiting for the
    /// look at the position before it, when that came later.
    after: BTreeMap<usize, Eval>,
    /// Bumped by every cancel: a look's answer from before is not wanted.
    epoch: u64,
    /// The look being searched: its epoch and the moves it searches after.
    looking: Option<(u64, usize)>,
    /// A search failed: practice waits until it is started again.
    failed: bool,
}

impl Practice {
    /// Practice from the position `moves` reach from `setup`, playing the side to move. Only
    /// positions played by standard rules (Chess960 included) are practised: the ratings are
    /// chess's. An illegal setup or move is refused.
    pub fn new(setup: Setup, moves: Vec<String>, host: &Host) -> Result<Practice, String> {
        if !setup.variant.standard_rules() {
            return Err("Only chess and Chess960 are practised".into());
        }
        if Board::new(setup.clone(), moves.clone())?.sans().len() != moves.len() {
            return Err("A move in this line can't be played".into());
        }
        let state = State {
            ply: moves.len(),
            moves,
            level: "max".into(),
            color: Color::White,
            resigned: false,
            setup,
            clock: None,
            times: None,
            flagged: None,
            thinking: false,
            epoch: 0,
            sparring: None,
            people: None,
        };
        let mut game = ComputerGame::new(state, Runtime::start(host))?;
        let turn = game.board().turn();
        game.set_color(turn);
        Ok(Practice {
            start: game.moves().len(),
            game,
            looked: BTreeMap::new(),
            ratings: BTreeMap::new(),
            after: BTreeMap::new(),
            epoch: 0,
            looking: None,
            failed: false,
        })
    }

    pub fn game(&self) -> &ComputerGame {
        &self.game
    }

    pub(crate) fn setup(&self) -> &Setup {
        self.game.setup()
    }

    pub fn moves(&self) -> &[String] {
        self.game.moves()
    }

    /// The player's side.
    pub fn color(&self) -> Color {
        self.game.color()
    }

    /// A search is running.
    pub fn busy(&self) -> bool {
        self.game.thinking() || self.looking.is_some()
    }

    /// The engine is to move.
    pub fn engine_turn(&self) -> bool {
        !self.game.over() && self.game.board().turn() != self.game.color()
    }

    #[cfg(test)]
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// The rating of the player's move at `index` in the moves, once known.
    pub fn rating(&self, index: usize) -> Option<Rating> {
        self.ratings.get(&index).copied()
    }

    /// The player's latest move: its index, and its rating once known.
    pub fn last_move(&self) -> Option<(usize, Option<Rating>)> {
        let board = self.game.board();
        let index = (self.start..self.moves().len())
            .rev()
            .find(|&index| board.turn_after(index) == self.color())?;
        Some((index, self.rating(index)))
    }

    /// The engine's best move where the player's move at `index` was played, once looked at.
    pub fn best_at(&self, index: usize) -> Option<&str> {
        self.looked.get(&index).map(|line| line.uci.as_str())
    }

    /// The engine's best move in the position the player is to move in now, once it has looked.
    pub fn hint(&self) -> Option<&str> {
        if self.engine_turn() || self.game.over() {
            return None;
        }
        self.best_at(self.moves().len())
    }

    /// The search to send now, if one is due: the engine's reply on its turn, else a look at the
    /// player's position not yet looked at. None while one runs.
    pub fn next(&mut self, host: &Host) -> Result<Option<Request>, String> {
        if self.busy() || self.failed || self.game.over() || !host.ready || !host.allowed {
            return Ok(None);
        }
        if self.engine_turn() {
            return Ok(self.game.search_start(host)?.map(|request| Request {
                kind: Kind::Reply,
                epoch: request.epoch,
                moves: request.moves,
                options: SearchOptions {
                    movetime: Some(MOVETIME),
                    ..request.options
                },
            }));
        }
        let count = self.moves().len();
        if self.looked.contains_key(&count) {
            return Ok(None);
        }
        self.looking = Some((self.epoch, count));
        Ok(Some(Request {
            kind: Kind::Look,
            epoch: self.epoch,
            moves: self.moves().to_vec(),
            options: self.options(),
        }))
    }

    fn options(&self) -> SearchOptions {
        let setup = self.setup();
        SearchOptions {
            fen: (!setup.is_standard_start()).then(|| setup.fen.clone()),
            chess960: setup.variant == Variant::Chess960,
            variant: None,
            movetime: Some(MOVETIME),
        }
    }

    /// The look of `request` is the one still wanted.
    fn wanted_look(&self, request: &Request) -> bool {
        self.looking == Some((request.epoch, request.moves.len())) && request.epoch == self.epoch
    }

    /// The engine's answer to `request`: a look is kept (and rates a move waiting for it), a
    /// reply rates the player's move and is played.
    pub fn answer(&mut self, request: &Request, line: Line, host: &Host) -> Vec<Effect> {
        match request.kind {
            Kind::Look => {
                if self.wanted_look(request) {
                    self.looking = None;
                    let count = request.moves.len();
                    self.looked.insert(count, line);
                    self.rate_at(count);
                }
                Vec::new()
            }
            Kind::Reply => {
                let count = request.moves.len();
                let current = request.epoch == self.game.state().epoch
                    && count == self.moves().len()
                    && !self.game.over();
                if current && let (Some(index), Some(score)) = (count.checked_sub(1), line.score) {
                    // The engine's score is its own; the player's is the other way round.
                    self.after.insert(index, score.for_side(false));
                    self.rate_at(index);
                }
                let search = super::computer::SearchRequest {
                    epoch: request.epoch,
                    count,
                    moves: request.moves.clone(),
                    level: self.game.level().to_string(),
                    options: request.options.clone(),
                };
                self.game.search_reply(&search, &line.uci, host)
            }
        }
    }

    /// The search of `request` failed: `Failed` unless it was cancelled meanwhile.
    pub fn failed_search(&mut self, request: &Request) -> Vec<Effect> {
        match request.kind {
            Kind::Look => {
                if !self.wanted_look(request) {
                    return vec![Effect::Cancelled];
                }
                self.looking = None;
                self.failed = true;
                vec![Effect::Failed]
            }
            Kind::Reply => {
                let search = super::computer::SearchRequest {
                    epoch: request.epoch,
                    count: request.moves.len(),
                    moves: request.moves.clone(),
                    level: self.game.level().to_string(),
                    options: request.options.clone(),
                };
                let effects = self.game.search_failed(&search);
                self.failed |= effects.contains(&Effect::Failed);
                effects
            }
        }
    }

    /// Rate the player's move at `index` once both the look before it and what it left are in.
    fn rate_at(&mut self, index: usize) {
        let (Some(look), Some(after)) = (self.looked.get(&index), self.after.get(&index)) else {
            return;
        };
        let (Some(best), Some(played)) = (look.score, self.moves().get(index)) else {
            return;
        };
        let rating = rate(played, &look.uci, best, *after);
        self.ratings.insert(index, rating);
    }

    /// The player's move, on their turn: whether it was played. A move that ends the game is
    /// rated at once: mate is the best there is, a draw scores even.
    pub fn play(&mut self, uci: &str, host: &Host) -> (bool, Vec<Effect>) {
        // A look still running carries on: it rates this move once it answers.
        let (played, mut effects) = self.game.play(uci, host);
        if !played {
            return (false, effects);
        }
        let index = self.moves().len() - 1;
        if self.game.over() {
            effects.retain(|effect| *effect != Effect::ComputerTurn);
            if self.game.winner() == Some(self.color()) {
                self.ratings.insert(index, Rating::Best);
            } else {
                self.after.insert(index, Eval::Cp(0));
                self.rate_at(index);
            }
        }
        (true, effects)
    }

    /// Back to the player's last turn, the move that went wrong undone; any search stops.
    pub fn takeback(&mut self, host: &Host) -> Vec<Effect> {
        if self.last_move().is_none() {
            return Vec::new();
        }
        let mut effects = self.game.takeback(host);
        if effects.is_empty() {
            return effects;
        }
        // The game cancelled its reply; a look stops with it.
        self.epoch += 1;
        self.looking = None;
        self.failed = false;
        let count = self.moves().len();
        self.ratings.retain(|index, _| *index < count);
        self.after.retain(|index, _| *index < count);
        self.looked.retain(|index, _| *index <= count);
        effects.retain(|effect| *effect != Effect::ComputerTurn || self.engine_turn());
        effects
    }

    /// Practice stops: a search still running is stopped.
    pub fn stop(self) -> Vec<Effect> {
        if self.busy() {
            vec![Effect::StopEngine]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn host() -> Host {
        Host {
            now: 0.,
            allowed: true,
            ready: true,
        }
    }

    fn line(uci: &str, cp: i32) -> Line {
        Line {
            uci: uci.into(),
            score: Some(Eval::Cp(cp)),
        }
    }

    fn practice(moves: &[&str]) -> Practice {
        let moves = moves.iter().map(|uci| uci.to_string()).collect();
        Practice::new(Setup::standard(), moves, &host()).unwrap()
    }

    /// The look at the position, the player's move, the reply that rates it: one cycle.
    fn cycle(practice: &mut Practice, played: &str, look: Line, reply: Line) -> Vec<Effect> {
        let request = practice.next(&host()).unwrap().expect("a look");
        assert_eq!(request.kind, Kind::Look);
        practice.answer(&request, look, &host());
        assert!(practice.play(played, &host()).0);
        let request = practice.next(&host()).unwrap().expect("a reply");
        assert_eq!(request.kind, Kind::Reply);
        practice.answer(&request, reply, &host())
    }

    #[test]
    fn moves_are_rated_against_the_engines_best() {
        let even = Eval::Cp(30);
        assert_eq!(rate("e2e4", "e2e4", even, Eval::Cp(-500)), Rating::Best);
        assert_eq!(rate("d2d4", "e2e4", even, Eval::Cp(20)), Rating::Best);
        assert_eq!(rate("g1f3", "e2e4", even, Eval::Cp(-20)), Rating::Good);
        assert_eq!(
            rate("b1c3", "e2e4", even, Eval::Cp(-40)),
            Rating::Inaccuracy
        );
        assert_eq!(rate("a2a4", "e2e4", even, Eval::Cp(-100)), Rating::Mistake);
        assert_eq!(rate("f2f3", "e2e4", even, Eval::Mate(-2)), Rating::Blunder);
        assert!(Rating::Mistake.went_wrong() && !Rating::Inaccuracy.went_wrong());
    }

    /// The player plays the side to move from the position given, after the moves that reached
    /// it: the root and the moves are the game's, so a repetition counts.
    #[test]
    fn practice_starts_from_the_position_with_its_history() {
        let practice = practice(&["e2e4"]);
        assert_eq!(practice.color(), Color::Black);
        assert_eq!(practice.moves(), ["e2e4"]);
        assert_eq!(practice.setup().fen, START);
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let mut practice = Practice::new(Setup::standard_at(fen), Vec::new(), &host()).unwrap();
        let request = practice.next(&host()).unwrap().unwrap();
        assert_eq!(request.options.fen.as_deref(), Some(fen));
        assert_eq!(request.options.movetime, Some(MOVETIME));
        assert!(Practice::new(Setup::of(Variant::Atomic), Vec::new(), &host()).is_err());
    }

    #[test]
    fn a_line_with_an_illegal_move_is_refused() {
        let moves = ["e2e4", "e7e5", "e2e5"].map(String::from).to_vec();
        assert!(Practice::new(Setup::standard(), moves, &host()).is_err());
    }

    #[test]
    fn each_move_is_rated_once_the_reply_scores_it() {
        let mut practice = practice(&[]);
        let effects = cycle(&mut practice, "e2e4", line("e2e4", 30), line("e7e5", -30));
        assert!(matches!(
            &effects[..],
            [Effect::Moved { computer: true, .. }]
        ));
        assert_eq!(practice.moves(), ["e2e4", "e7e5"]);
        assert_eq!(practice.rating(0), Some(Rating::Best));
        // A pawn given away: the reply's score is the engine's, +100 for Black.
        cycle(&mut practice, "a2a4", line("g1f3", 30), line("d7d5", 100));
        assert_eq!(practice.rating(2), Some(Rating::Mistake));
        assert_eq!(practice.last_move(), Some((2, Some(Rating::Mistake))));
        assert_eq!(practice.best_at(2), Some("g1f3"));
    }

    /// A move made while the look still runs waits for it: the reply is not sent until the look
    /// answers, and the move is rated once both are in.
    #[test]
    fn a_move_before_the_look_answers_is_rated_after_it() {
        let mut practice = practice(&[]);
        let look = practice.next(&host()).unwrap().unwrap();
        assert!(practice.play("e2e4", &host()).0);
        assert_eq!(practice.next(&host()).unwrap(), None);
        practice.answer(&look, line("d2d4", 30), &host());
        let reply = practice.next(&host()).unwrap().unwrap();
        assert_eq!(reply.kind, Kind::Reply);
        assert_eq!(reply.moves, ["e2e4"]);
        assert_eq!(practice.rating(0), None);
        practice.answer(&reply, line("e7e5", -25), &host());
        assert_eq!(practice.rating(0), Some(Rating::Best));
    }

    #[test]
    fn the_hint_is_the_engines_best_move_on_the_players_turn() {
        let mut practice = practice(&[]);
        assert_eq!(practice.hint(), None);
        let look = practice.next(&host()).unwrap().unwrap();
        practice.answer(&look, line("e2e4", 30), &host());
        assert_eq!(practice.hint(), Some("e2e4"));
        practice.play("d2d4", &host());
        assert_eq!(practice.hint(), None);
    }

    /// A takeback while the engine thinks stops its search, goes back to the player's turn
    /// and forgets the rating of the move taken back; the reply that comes later is dropped.
    #[test]
    fn a_takeback_while_the_engine_thinks_stops_it_and_drops_its_reply() {
        let mut practice = practice(&[]);
        cycle(&mut practice, "e2e4", line("e2e4", 30), line("e7e5", -30));
        let look = practice.next(&host()).unwrap().unwrap();
        practice.answer(&look, line("g1f3", 30), &host());
        practice.play("f2f3", &host());
        let reply = practice.next(&host()).unwrap().unwrap();
        let effects = practice.takeback(&host());
        assert_eq!(effects, [Effect::StopEngine]);
        assert_eq!(practice.moves(), ["e2e4", "e7e5"]);
        assert!(!practice.busy());
        // The look at this position is kept: the hint is there at once, with no search.
        assert_eq!(practice.hint(), Some("g1f3"));
        assert_eq!(practice.next(&host()).unwrap(), None);
        assert!(
            practice
                .answer(&reply, line("d8h4", 500), &host())
                .is_empty()
        );
        assert_eq!(practice.moves(), ["e2e4", "e7e5"]);
        assert_eq!(practice.rating(2), None);
        // A failure of the cancelled search is silent.
        assert_eq!(practice.failed_search(&reply), [Effect::Cancelled]);
        assert!(!practice.failed());
    }

    /// A takeback after a rated mistake takes back the move and the engine's reply.
    #[test]
    fn a_mistake_is_taken_back_with_the_reply() {
        let mut practice = practice(&[]);
        cycle(&mut practice, "f2f3", line("e2e4", 30), line("e7e5", 120));
        assert_eq!(practice.rating(0), Some(Rating::Mistake));
        assert_eq!(practice.takeback(&host()), [Effect::StopEngine]);
        assert!(practice.moves().is_empty());
        assert_eq!(practice.rating(0), None);
        assert_eq!(practice.hint(), Some("e2e4"));
    }

    /// A takeback while the look runs stops it; its answer is dropped and the position is
    /// looked at again.
    #[test]
    fn a_takeback_during_a_look_drops_its_answer() {
        let mut practice = practice(&[]);
        cycle(&mut practice, "e2e4", line("e2e4", 30), line("e7e5", -30));
        let look = practice.next(&host()).unwrap().unwrap();
        assert_eq!(practice.takeback(&host()), [Effect::StopEngine]);
        assert!(practice.answer(&look, line("g1f3", 30), &host()).is_empty());
        assert_eq!(practice.best_at(2), None);
        assert_eq!(practice.failed_search(&look), [Effect::Cancelled]);
        let again = practice.next(&host()).unwrap();
        assert_eq!(again, None, "the start was looked at already");
        assert_eq!(practice.hint(), Some("e2e4"));
    }

    /// Before your first move there is nothing to take back: the moves that reached the position
    /// stay.
    #[test]
    fn the_moves_before_practice_are_never_taken_back() {
        let mut practice = practice(&["e2e4", "e7e5"]);
        assert_eq!(practice.last_move(), None);
        assert!(practice.takeback(&host()).is_empty());
        assert_eq!(practice.moves(), ["e2e4", "e7e5"]);
        cycle(&mut practice, "g1f3", line("g1f3", 30), line("b8c6", -30));
        assert_eq!(practice.last_move(), Some((2, Some(Rating::Best))));
        practice.takeback(&host());
        assert_eq!(practice.moves(), ["e2e4", "e7e5"]);
        assert!(practice.takeback(&host()).is_empty());
    }

    #[test]
    fn stopping_stops_a_running_search_only() {
        assert!(practice(&[]).stop().is_empty());
        let mut looking = practice(&[]);
        looking.next(&host()).unwrap().unwrap();
        assert_eq!(looking.stop(), [Effect::StopEngine]);
    }

    #[test]
    fn a_failed_search_stops_practice_until_a_takeback() {
        let mut practice = practice(&[]);
        let look = practice.next(&host()).unwrap().unwrap();
        assert_eq!(practice.failed_search(&look), [Effect::Failed]);
        assert!(practice.failed());
        assert_eq!(practice.next(&host()).unwrap(), None);
    }

    #[test]
    fn mate_is_the_best_move_and_ends_the_game() {
        let fen = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";
        let mut practice = Practice::new(Setup::standard_at(fen), Vec::new(), &host()).unwrap();
        let look = practice.next(&host()).unwrap().unwrap();
        practice.answer(&look, line("a1a8", 1000), &host());
        let (played, effects) = practice.play("a1a8", &host());
        assert!(played);
        assert!(!effects.contains(&Effect::ComputerTurn));
        assert_eq!(practice.rating(0), Some(Rating::Best));
        assert_eq!(practice.next(&host()).unwrap(), None);
    }

    #[test]
    fn nothing_is_searched_while_the_engine_may_not_play() {
        let mut practice = practice(&[]);
        let held = Host {
            allowed: false,
            ..host()
        };
        assert_eq!(practice.next(&held).unwrap(), None);
        assert!(!practice.busy());
    }
}
