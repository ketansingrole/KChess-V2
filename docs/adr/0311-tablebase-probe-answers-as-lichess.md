# 0311. A probe of the offline tablebases answers as Lichess's tablebase does, and leaves to others what it does not cover

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A position lookup's tablebase answer comes either from the tables on this computer or from
Lichess's tablebase (`lichess::lookups`), and the two must read the same. The tables on disk
cover fewer positions than Lichess's: at most five pieces, no castling rights, and only the
tables downloaded so far. Game reviews and your endgames also read the tables, and a win or loss
the fifty-move rule may spoil is not a sure result.

## Decision
- `Tablebases::lookup` answers as Lichess's tablebase does: the position's outcome for the side to
  move, and each move's for the side to move after it, the best first. A position the tables on
  disk do not cover (more pieces, castling rights, or a missing table) answers `None`, so Lichess's
  tablebase is asked instead.
- `probe` ranks moves as Lichess does: by the opponent's outcome after it (their loss first), then
  a mate, then a win that resets the fifty-move count, then the fastest win; in a loss, the
  longest resistance.
- `outcome` encodes the result for the side to move as 2 a win, 1 a win the fifty-move rule may
  spoil, 0 a draw (cursed wins and blessed losses among them), -1 and -2 the same for a loss; and
  `None` when the tables do not cover the position.
- `verdict`, for a game review, answers only sure results (2, 0, -2) with the best move a lookup
  would rank first; a win or loss the fifty-move rule may spoil is left to the engine.
- `slips::scan` judges a game only at the player's own moves from five pieces or fewer
  (`PIECES`). The first position there that `outcome` decides surely (2 won, 0 drawn, -2 lost) is
  what the game reached (`Scanned::reached`, with its pieces from `material`); a win or loss the
  fifty-move rule may spoil is not. Each move is judged by the opponent's outcome after it,
  negated, and a move that turns a sure win into a draw or loss, or a draw into a loss, is a slip.
  The scan stops at the first slip, since what follows comes of it. Your endgames
  (`gamedb::endgames`) lists those moves, and Insights (`store::insights`) counts the endgames
  reached and the slips that match their goal.
- `position_lookup` asks the tablebases on this computer only for standard chess and Chess960
  (Chess960 endgames are standard ones); Lichess's tablebase answers the rest and every other
  variant. A game database lookup is local and is answered before, with nothing to keep.

## Consequences
The offline and online answers of a lookup can be swapped without the player seeing a
difference, so a change to the ranking or categories must follow Lichess's. `slips` reads the
numbers `outcome` returns, so their meaning cannot change without it.

## Where
- `crates/kchess-core-store/src/tablebase/mod.rs`: `Tablebases::lookup`, `probe`, `rank`, `category`, `judged`, `outcome`, `verdict`
- `crates/kchess-core-store/src/tablebase/slips.rs`: `scan`, `Scanned`, `Slip`, `material`
- `crates/kchess-core-gamedb/src/gamedb/endgames.rs`
- `crates/kchess-core-store/src/store/insights.rs`
- `crates/kchess-core-engine/src/engine/review/scores.rs`: `tablebase_evals`
- `crates/kchess-core-lichess/src/lichess/lookups.rs`
- `crates/kchess-core/src/facade/studies.rs`: `position_lookup`
