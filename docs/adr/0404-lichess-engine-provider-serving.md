# 0404. Serving a Lichess-registered engine yields to the person and always ends its answer

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
While serving is on, a task long-polls Lichess's engine host for analysis requests to the
engines registered with this profile's provider secret, runs each on this computer's engine and
streams the engine's output back as it searches. The engine is shared with the person's own
analysis, games and reviews, and no engine may help while they play a live game. Lichess asks
every engine for chess in Chess960 mode.

Several things go wrong without care:
- A host that answers a poll at once with nothing turns the loop into a busy loop.
- A live game that begins while a poll is waiting finds no search to interrupt, so the request
  that poll returns would be searched during the game.
- The engine slot's idle countdown stops when a job begins; a path that never restarts it (a
  refused request, a failed engine start) keeps a warm engine open for good.
- A request whose upload is cancelled before its head is written is dropped unsent, so the
  asker never hears the search ended. This was seen in CI on 2026-12-02, an upload lost on a
  loaded runner.
- An interrupted job's upload still waits for its turn and for Lichess's answer, which could
  hold serving up indefinitely.
- A serving loop that ended late could clear the state of a newer start.

## Decision
- A search leases the engine at the lowest priority, `Priority::Review`, so the person's own
  work takes it first. A live game cancels the search in progress (`Provider::interrupt`), and
  no request is taken until it ends (`blocked`, rechecked every `BLOCKED_WAIT`).
- Polls that found nothing are spaced by at least `MIN_POLL`.
- After a request is acquired and its job token is registered (`Inner::begin_job`), `blocked` is
  asked again, and a request that arrived during a live game is left unanswered.
- On every way out of a request, refused or failed included, the job ends and the engine slot is
  released (`EngineSlot::release`), so its idle countdown starts again.
- A request's variant maps to Fairy-Stockfish's name, or to `None` for chess, which runs in
  Chess960 mode (`rules`, `job::rules_option`).
- An ended job ends the upload's body, never the request: the body stream stops at the job's
  cancellation or when the search drops its sender, so the upload closes with the `bestmove`
  or without one. Only the end of serving aborts the request itself.
- Lichess closing the upload first (the asker went away) cancels the job. After an interrupted
  job's search ends, its upload is awaited only up to the host's `request_timeout`, then counts
  as `timed_out`.
- Each start takes a new generation; a serving loop clears `running`, and `begin_job` and
  `end_job` touch it, only while it still holds that loop's generation.

## Consequences
A change to the serving loop must keep the recheck of `blocked` after `begin_job`, the release on
every path, and the body-not-request cancellation; cancelling the upload future on a job's end
would bring back lost answers. Serving yields the engine to everything else and so may answer
slowly while the person works.

## Where
- `crates/kchess-core-engine/src/engine/provider.rs`: `Provider`, `Inner::begin_job`,
  `Inner::end_job`, `serve`, `answer`, `rules`, `MIN_POLL`, `BLOCKED_WAIT`
- `crates/kchess-core-engine/src/engine/slot.rs`: `EngineSlot::keep`, `EngineSlot::release`
- `crates/kchess-core-base/src/external_engine.rs`: `ExternalEngineHost`
- `crates/kchess-core-lichess/src/lichess/external_engine.rs`: `EngineHost::submit`, whose upload
  ends when its body ends, or when Lichess closes the request because the asker went away
