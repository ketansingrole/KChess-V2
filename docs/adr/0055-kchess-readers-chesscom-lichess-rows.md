# 0055. Chess.com games are kept as the rows Lichess games become, in Lichess's words

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A game from a Chess.com player's monthly archive (`api.chess.com/pub/player/{name}/games/{yyyy}/{mm}`) is read by History, the review queue, insights and mistake drills, which already read Lichess games.

## Decision
`game_row` turns it into the row a Lichess game becomes, with Lichess's words for its speed, variant and how it ended, so those features read both alike.

## Consequences
New Chess.com fields must be mapped into the Lichess vocabulary rather than added as Chess.com-only values.

## Where
- `crates/kchess-readers/src/chesscom.rs`: `module`
- `crates/kchess-readers/src/chesscom.rs`: `game_row`
