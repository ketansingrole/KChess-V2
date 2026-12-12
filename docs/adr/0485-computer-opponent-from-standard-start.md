# 0485. The computer plays as people or a player only from the standard start, and Stockfish's strength follows whom it plays as

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
In a new game against the computer, the computer can play as Stockfish, as people of a rating
band (their moves in the opening, then their kind of mistakes), or as a player whose games were
downloaded to the Database page (Player's games), whose openings it imitates. The bands' and the
player's moves come from games that start from the usual position, so from a Chess960 start,
another variant or a pasted position there are no games to follow. Once a player's games run out,
Stockfish plays on; people of a band play at their own strength, not at a Stockfish level.

## Decision
- The _Opponent_ list is shown only when the game starts from the standard position, and a game
  from any other start is played by Stockfish whatever was picked (`GameOptions::chosen`).
- Picking a player looks up their latest rating in their games and sets _Stockfish strength_ to
  the nearest level (`GameOptions::match_rating`), since Stockfish takes over once their games
  run out.
- Picking a band hides _Stockfish strength_: the band's play sets its own strength.

## Consequences
A start other than the standard position cannot offer people or a player until their moves can be
followed from it. Changing how Stockfish continues after a player's games must keep the strength
set to their rating, or say what the strength then means.

## Where
- `crates/kchess-page-computer/src/options.rs`: `GameOptions::chosen`, `GameOptions::match_rating`,
  `subscribe`, `Render for GameOptions`
- `crates/kchess-domain/src/training/engine_levels.rs`: `nearest`
- `crates/kchess-page-computer/src/draw.rs`: `ComputerPage::render_opponent_identity` (the level
  picker on the opponent's line is hidden for people of a band, who play at their own strength;
  the line says whether a player's moves still come from their games or Stockfish took over)
