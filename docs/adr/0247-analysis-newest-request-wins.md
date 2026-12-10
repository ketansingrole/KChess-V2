# 0247. An analysis ends with one final update, the newest request wins, and a late start or stop changes nothing

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A window asks for analysis with `startAnalysis` and ends it with `stopAnalysis`, and the core
runs a connection's calls in any order: a stop sent before a start can land after it. Several
connections (windows) can analyse at once, but the scheduler gives the whole thread budget to one
lease at a time (`EngineContext::lease`). Two connections starting at the same moment would each
find nothing to interrupt and both keep a request, the later one then waiting for the engine
forever behind an infinite analysis.

## Decision
- A request streams `engine:analysis` updates while its lines change, at most every
  `EMIT_EVERY`, and ends with exactly one final update: `completed` when the search finished,
  `interrupted` when it was superseded or stopped (never completed), or `failed` with the error.
  `start_analysis` returns the request's id at once; the analysis runs on its own task.
- A client numbers its requests (`clientId`, rising). `State::newest_client` holds the newest one
  a start or a stop named; a start naming it or an older one comes too late and is refused as
  aborted, leaving what runs alone. A stop naming a client is remembered even before the
  connection's first start, since that start may be the one it was sent after; a stop naming an
  older client than the search running leaves that search, engine and all, running.
- One `AnalysisEngine` per connection. The newest request wins across connections: starting one
  interrupts every other connection's analysis, whose window starts it again when the person
  returns to it. `Analysis::admit` holds the `admission` lock from reserving the new request to
  interrupting the others, so the two are one step, and a refused request interrupts nothing.
- Variants other than Chess960 go to the bundled Fairy-Stockfish, whatever engine is chosen.
- In `AnalysisEngine::start_pending`, the request's `Finish` is declared after its `Place`, so it
  drops first: the analysis stops being current and its engine's idle countdown starts before
  the next analysis in line may begin.
- `Session::emit` calls the sink after the progress lock is released.

## Consequences
A change to starting or stopping must keep a late stop from ending a newer search, a late start
from running, and two simultaneous starts from both holding a request. Reordering the locals in
`start_pending`'s task lets the next analysis start while the previous one is still current.
Whichever window asked last takes the engine from every other window.

## Where
- `crates/kchess-core-engine/src/engine/analysis.rs`: `Analysis`, `Analysis::admit`,
  `Analysis::stop_mine`, `AnalysisEngine::reserve`, `AnalysisEngine::start_pending`,
  `AnalysisEngine::stop_client`, `State`, `Session`, `analyse`
- `crates/kchess-core-engine/src/engine/job.rs`: `Line`, `Place`
