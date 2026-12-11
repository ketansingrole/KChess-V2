# 0297. Guess the move asks the engine while you think, and a guess waits for the engine's answer

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Guess the move scores a guess against the move played where that move holds up, and against the
engine's best where it went wrong (`kchess_domain::training::guess`). That needs the engine's best
lines for the position, its evaluation after the move played and, unless one of those already
gives it, its evaluation after the guess. Searching all of that only once the guess is made keeps
the player waiting.

The page learns whether the engine is installed from the core, asynchronously. A guess made before
that answer arrived was judged at once as if there were no engine: on Windows CI (2026-11-10) the
game showed `d5` where the engine marks `d5?!`.

An engine search may never reach the depth asked for.

A look's time was first counted from the request. On a loaded machine, starting the engine and
handing it the position used up the look's two seconds, and a guess was judged with no engine
lines (`d5` where the engine marks `d5?!`, Windows CI, 2026-11-10 to 2026-11-17).

## Decision
- When it is the player's turn, the engine looks at the position (`Probe::Best`, its best lines),
  then at the position after the move played (`Probe::Played`) unless the best lines or the end of
  the game already tell how good it is. A guess made meanwhile waits in `pending` and is judged by
  the look under way when it is done; the position after the guess is searched (`Probe::Guess`)
  only when neither of the others tells its evaluation.
- Each look stops at `PROBE_DEPTH` or after `PROBE_TIME` of the engine's search, whichever comes
  first, so a search that never reaches its depth still ends.
- Until the core says whether the engine is installed (`engine_ready` is none), a guess waits in
  `pending`; `engine_known` then judges it with the engine, or without when it is missing or a live
  Lichess game forbids assistance.
- The guess waiting for its verdict is drawn as an arrow over the position it was made in. It is
  the player's own move, just made, so it is not a hint.
- The guess home lists the famous games last: a long list, under the cards that take a game of
  your own.
- A look (`EngineLook`) ends at its depth or after its time of the engine's own search, counted
  from the engine's first report (`EngineLook::reported`), not from the request: the same
  position gets the same verdict however busy the machine.
- Until that first report, a look waits at most `LOOK_START` (20 seconds). The core bounds an
  engine's start and answers a failed one with an error, so `LOOK_START` only ends a look whose
  engine went silent.

## Consequences
A guess must never be judged before `engine_ready` is known: the
`a_guess_before_the_engine_answers_waits_for_it` test holds that. A change to the probe order must
keep a pending guess picked up by whichever look finishes, and every look bounded by `PROBE_TIME`.

Counting a look's time from the request again lets a slow engine start eat the look and judge
guesses without the engine. Lowering `LOOK_START` towards the engine's start time ends looks
whose engine was only slow to start.

## Where
- `crates/kchess-page-practice/src/guess.rs`: `GuessMoves::guess`, `GuessMoves::engine_known`,
  `GuessMoves::judge_pending`, `GuessMoves::start_probe`, `GuessMoves::probe_done`,
  `GuessMoves::redraw`, `GuessMoves::render_home`
- `crates/kchess-domain/src/training/guess.rs`: `judge`
- `apps/gpui/src/e2e/practice.rs`: `a_guess_before_the_engine_answers_waits_for_it`
- `crates/kchess-ui-board/src/position_engine.rs`: `EngineLook`, `EngineLook::start`,
  `EngineLook::reported`, `LOOK_START`
- `crates/kchess-page-watch/src/broadcast_engine.rs`: uses `EngineLook` for its preview
