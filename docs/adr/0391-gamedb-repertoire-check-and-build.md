# 0391. A repertoire is checked by position lookups across databases, and against Your games by replaying each game once

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A repertoire arrives as steps: a position (FEN) and the moves it plays there. Checking it against
the databases asks, for each position where it is the repertoire's side to move, what the games
played there, at any depth and through transpositions, as the explorer and the novelty mark ask.
Checking it against Your games asks the opposite question: where each of the person's own games
left the repertoire. Your games are a few thousand, so one pass that replays each game once costs
less than one lookup a repertoire position. Building a repertoire asks a third question: what a
player actually plays from the standard start.

## Decision
- `gameDbRepertoire` (`check`) looks each step's position up in every database at once through
  `explore::moves_from` and judges each of the repertoire's moves there by the games with
  `kchess_domain::training::repertoire_check::verdict`, against the most played move the
  repertoire does not play. A position that is not legal standard chess answers no games, and a
  move that is not legal there is left out.
- `gameDbRepertoireGames` and `gameDbRepertoirePlayer` (`follow`) replay each game of the player
  with the side once through the repertoire's positions, found by position key, both sides', so a
  transposition stays in it. A game that does not start in the repertoire goes in at the first of
  its positions it reaches. It leaves at a move the repertoire does not have, or at the first
  position outside it after being in it (past its end); it does not come back in. For the
  repertoire's own side every move that left it is counted; for the other side every move that
  side chose where the repertoire waits for its reply, in it or not.
- `gameDbRepertoireBuild` (`build`, `grow`) counts the player's games from the standard start only,
  since a built repertoire is a tree from there, move by move to `BUILT_PLIES` half-moves. A move
  is kept when played in `BUILT_GAMES` games at least: at the player's turn their most played one;
  at the other side's, replies played in `BUILT_SHARE` percent of the position's games, at most
  `BUILT_REPLIES`, most played first. The tree stops at `BUILT_MOVES` moves.
- `verdict` judges a repertoire's move by the games of its position. A position with fewer than
  `ENOUGH` (20) games says nothing against it (`Played`). Otherwise a move no game played is
  `Unplayed`; one played in under `RARE` (5%) of the position's games is `Rare`; one whose score
  is at least `WEAKER` (8 points) below the most played other move's is `Weaker`, judged only when
  both have `SCORED` (10) games or more. A score (`Counts::score`) is the share of the points the
  side that played the move won in its games with a result, a draw half a point.

## Consequences
The check against Your games is one read of the games table; a database with many more games than
Your games would be better served by lookups, and moving `follow` onto other databases should
measure that first. A transposition into the repertoire after leaving it is not followed. A built
repertoire ignores games from another start. The build thresholds are chosen, not measured.

## Where
- `crates/kchess-core-gamedb/src/gamedb/repertoire.rs`: `check`, `your_games`, `player_games`,
  `follow`, `counted_moves`, `positions`, `build`, `grow`, `BUILT_PLIES`, `BUILT_GAMES`,
  `BUILT_SHARE`, `BUILT_REPLIES`, `BUILT_MOVES`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `moves_from`
- `crates/kchess-domain/src/training/repertoire_check.rs`: `Counts`, `Counts::score`, `Verdict`, `verdict`, `ENOUGH`, `RARE`, `SCORED`, `WEAKER`
