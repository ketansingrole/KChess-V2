# 0475. Broadcast alerts are polled around each round's start, and a tournament's alert lasts until every round has ended

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess sends no notice when a broadcast round goes live: the only way to learn it is to read
the tournament again. A tournament's rounds are not fixed either: Lichess may add rounds until
the tournament is over, and may drop one. A player can ask to be alerted about every round of a
tournament or about one round alone, and may later turn one round of a whole tournament's alert
off.

## Decision
- One task for the core's life (`AlertWatch`, started once on the core's `TaskTracker` so the
  core's close waits for it) looks at each alerted tournament when it is due, and is woken when
  the alerts change.
- A tournament is looked at every minute (`SOON`) from `NEAR` (10 minutes) before a chosen
  round's start until it goes live, for up to `LATE` (3 hours) after it was due; otherwise at
  most every `LATER` (15 minutes). While Lichess cannot be reached the wait starts at `RETRY`
  and doubles with each failure in a row, up to `LATER * 2` (`retry_after`).
- A round that goes live is announced once on `broadcast:round-started` and recorded in
  `BroadcastAlert.told`; `told` keeps only rounds the tournament still has.
- A round's alert ends once its round was told, has finished or left the tournament. A
  tournament's alert ends only once it has rounds and every one has finished, because Lichess may
  add rounds until then.
- A tournament's alert covers its rounds: turning one of its rounds on changes nothing. Turning
  one round off while the whole tournament is alerted replaces the tournament's alert with one
  alert per remaining round not yet begun or told.

The Watch page reloads its alerts on `BroadcastRoundStarted`, since a round that went live may
have ended its alert.

## Consequences
The watch costs one request per alerted tournament every 15 minutes at rest, and one a minute
per tournament with a round about to start or running late. A tournament's alert stays stored
until Lichess marks every round finished. A change to `set` must keep a tournament's alert and
its own round alerts from both announcing the same round.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/alerts.rs`: `AlertWatch`, `look`, `wait_for`,
  `retry_after`, `set`, `look_at_broadcast`, `SOON`, `NEAR`, `LATE`, `LATER`, `RETRY`
- `crates/kchess-page-watch/src/page.rs`: `WatchPage::subscribe`
