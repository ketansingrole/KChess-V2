# 0348. A downloaded player's insights are made from their database's PGN headers into an account's report rows, without an engine

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Insights over a game database's player (`gameDbInsights`) must mean the same as an account's
report, which `store::insights` builds from synced games' columns, replays, clocks and reviews.
A game in a database has no such columns: what a synced game stores, a database game has only in
its PGN headers and moves. Lichess names its events "Rated blitz game" or "Casual blitz game";
other events say nothing of rating, though a download that asked for rated games only holds
nothing else. Lichess's `Termination` says "Time forfeit" or "Abandoned", Chess.com's "won on
time" or "game abandoned". A database holds standard chess only. A database game may carry
`%eval`s where Lichess analysed it, but nothing runs an engine over it.

## Decision
The player's games are made into the same `Row`s, replays, clocks and mistakes an account's
report takes, and counted by `store::insights::results`:
- speed from `TimeControl`; when it was played from `UTCDate` and `UTCTime`, with a date alone
  giving its weekday (1 January 1970 was a Thursday) and no hour; the local weekday and hour by
  the same SQLite `strftime('%w %H', …, 'localtime')` an account's report uses, -1 when unknown;
- rated from the event name, every game rated when the download asked for rated games only,
  unknown otherwise; a speed, rated or period filter keeps only games where that is known;
- the ending as Lichess's status names it: mate and stalemate from the last position, timeout,
  cheat or out of time from `Termination`, else resign or draw;
- mistakes from the `%eval`s (`review::pgn_review`) run through the same analysis a synced
  game's review takes; a review that cannot be analysed leaves the game unreviewed;
- a variant filter other than standard gives an empty report.
The newest `ROW_LIMIT` games are counted: the query reads by day newest first and stops at an
earlier day once enough are kept, then sorts to the second where the games say, games of one
moment in database order. Of those, the newest are replayed and their notes read within the
same limits as an account's (`Replays`, `Clocks`, `Mistakes`).

## Consequences
A change to how an account's report reads a column, a local time or an ending must be made here
too, or the two reports stop meaning the same. Games without headers count only where a filter
does not need what they lack.

## Where
- `crates/kchess-core-gamedb/src/gamedb/insights.rs`: `insights`, `newest_finished_games`,
  `weekday_and_hour`, `rated`, `ending`
- `crates/kchess-core-store/src/store/insights.rs`: `results`, `Row`
