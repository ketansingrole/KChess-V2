# 0055. Chess.com games are kept as the rows Lichess games become, in Lichess's words

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A game from a Chess.com player's monthly archive (`api.chess.com/pub/player/{name}/games/{yyyy}/{mm}`) is read by History, the review queue, insights and mistake drills, which already read Lichess games.

A Chess.com game records the player's rating after it and no rating change, where a Lichess game
records the rating before it and the change.

## Decision
`game_row` turns it into the row a Lichess game becomes, with Lichess's words for its speed, variant and how it ended, so those features read both alike.

`rating_history` takes a Chess.com account's rated games' rating as it stands, and a Lichess
account's as its rating plus the change, skipping Lichess games without a change; the last
rating each day, per variant, makes the series.

A Chess.com game's id is kept as `cc-l` (live) or `cc-d` (daily) and its number; Lichess game ids
are alphanumeric, so the dash keeps the two apart and one `game_id` check accepts both.
A Chess.com player's games are kept under the account `name@chess.com` (`ACCOUNT_SUFFIX`,
`account_of`); a Lichess name has no `@`, so the two never meet, and `username_of` reads the
suffix in any case. A name is what Chess.com accepts: 3 to 25 ASCII letters, digits, `_` or `-`
(`is_username`).

The store keeps a Chess.com player's games in `games` under `account_of` of the player as stored
(their first spelling, whatever case an archive uses), so History, reviews, insights and drills
read them unchanged.

## Consequences
New Chess.com fields must be mapped into the Lichess vocabulary rather than added as Chess.com-only values.

## Where
- `crates/kchess-readers/src/chesscom.rs`: `module`
- `crates/kchess-readers/src/chesscom.rs`: `game_row`
- `crates/kchess-core-store/src/store/games.rs`: `rating_history`
- `crates/kchess-domain/src/misc/patterns.rs`: `game_id`
- `crates/kchess-domain/src/chesscom.rs`: `is_game_id`, `ACCOUNT_SUFFIX`, `account_of`, `username_of`, `is_username`
- `crates/kchess-core-store/src/store/chesscom.rs`: `stored`, `save_archive`, `finish_sync`
