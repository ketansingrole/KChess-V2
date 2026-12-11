# 0535. Lichess's game status is read by its own names and meanings, keeping one KChess does not know

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess says how a game stands in its `status` field: `created` (made, before its first move),
`started`, or how it ended. Several names do not mean what they read as: `timeout` is a player
who left the game and the other claimed it, while `outoftime` is a clock that ran out; `noStart`
is a player who never made a first move; `variantEnd` is a variant's own win (three checks, the
king on the hill, ...). Lichess may add a status at any time.

## Decision
`GameStatus` lists the statuses KChess knows, by Lichess's keys. A field holding one is a
`Named<GameStatus>`, which keeps a status KChess does not know as Lichess sent it, and
`status_label` shows that text when there is no label. A game is live while its status is
absent, `created` or `started`; `aborted` and `noStart` count as ended before it was played out.

## Consequences
A new Lichess status reads and shows without a change to KChess, as its raw key. Labels follow
Lichess's meanings (`timeout` is "Left the game", `outoftime` is "Time out"), not the words of
the keys.

## Where
- `crates/kchess-domain/src/records/games.rs`: `GameStatus`, `is_game_in_progress`, `status_label`
