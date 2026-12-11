# 0365. Practice is the computer game at full strength, with a look at each of the player's positions rating their moves

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Practice with the computer starts from any position and plays a game against the engine at full
strength, in which each of the player's moves is rated as it is played, a hint names the engine's
move, and a move that went wrong can be taken back. The computer game already holds a game from
a root FEN and the moves since (so repetitions count), its turns, its epochs and its takeback.
The ratings are chess's: they follow Lichess's thresholds, as reviews and Guess the Move judge
moves, which mean nothing under other variants' rules.

## Decision
- The game is a `ComputerGame` at `EngineLevel::Max`, the player taking the side to move. Only
  setups played by standard rules (chess and Chess960) are practised; an illegal setup or move is
  refused.
- The moves before practice started are the position's history: they are never taken back, and
  the player's latest move is looked for only after them.
- Beside the game, practice looks (`Kind::Look`) at each position the player is to move in: the
  engine's best move there is the hint, and its score the bar the player's move is rated against.
  The engine's reply (`Kind::Reply`) scores the position after the player's move, from the
  engine's side; turned to the player's side, it rates that move with `guess::flaw`. The played
  move equal to the engine's, or one losing at most `BEST_LOSS` (20) centipawns without a flaw,
  is rated best. Both searches think for `MOVETIME` (one second).
- The look and the reply may answer in either order: what a move left waits for the look before
  it, and a look still running when the player moves carries on and rates the move once it
  answers.
- A move that ends the game is rated at once: mate is the best there is, and a draw scores even.
- One search runs at a time: the frontend asks `next` for the search to send after every change,
  answers it with `answer` or `failed_search`, and stops the engine on `Effect::StopEngine`. A
  failed search holds practice until it is started again.
- A takeback goes back to the player's last turn. The game cancels its reply, and practice bumps
  its own epoch so that a look's answer from before is not wanted; ratings and looks past the new
  position are dropped.
- On the analysis board, the analysis engine rests while practice runs (`AnalysisPage::analyse`
  stops when `computer` is set): its lines would tell the player the moves.
- The page sends the search practice asks for next after every change, and sends a stop only
  when no search follows: a new search supersedes the one before it in the core, and a stop the
  core ran after the new search would end that one instead.
- The running search is held as a task; a takeback drops it, so the answer of the search taken
  back never reaches practice.
- The engine's move is added to the tree after the practice line, and the board is brought back
  to it even when the player was looking elsewhere in the tree.
- A move made on the board when it is not the player's turn in practice is undone at once: the
  board has already played it.

## Consequences
Changing `guess::flaw`'s thresholds changes practice ratings along with reviews and Guess the
Move. A look must not be cancelled by the player's move, or that move is never rated. Opening
practice to another variant needs ratings for that variant first.

Sending a stop after a new search ends that search, and practice waits for an answer that never
comes. Keeping the search task across a takeback lets an answer for a position no longer on the
board rate or play a move.

## Where
- `crates/kchess-domain/src/games/practice.rs`: `Practice`, `rate`, `Kind`, `Request`, `MOVETIME`, `BEST_LOSS`
- `crates/kchess-domain/src/games/computer.rs`: `ComputerGame`
- `crates/kchess-domain/src/training/guess.rs`: `flaw`
- `crates/kchess-page-analysis/src/computer_practice.rs`: `ComputerPractice`,
  `AnalysisPage::start_computer_practice`, `AnalysisPage::computer_effects`,
  `AnalysisPage::computer_moved`, `AnalysisPage::computer_takeback`,
  `AnalysisPage::computer_attempt`
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::analyse`
