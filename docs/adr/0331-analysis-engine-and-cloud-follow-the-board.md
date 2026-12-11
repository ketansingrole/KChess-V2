# 0331. The analysis board asks Lichess's cloud only once the board rests, and offers Stockfish only after the core says it is missing

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The analysis board shows Lichess's cloud evaluation for the position shown. Stepping quickly
through a game would send every position on the way to Lichess. The core says whether this
computer's engine can analyse only after the page asks; until then the page does not know whether
Stockfish needs setting up.

## Decision
- `AnalysisPage::ask_cloud` waits `CLOUD_DELAY` (300 ms) before asking, and keeps the lookup in
  `AnalysisPage::cloud_task`: asking again replaces the task, which drops the lookup before it, so
  its answer never lands and the core cancels it (ADR 0119).
- `AnalysisPage::engine_ready` is `None` until the core answers: the page neither offers to set
  Stockfish up nor makes room for the engine's lines while it asks (`engine_status`,
  `render_engine`).

## Consequences
The cloud evaluation shows at least 300 ms after the board settles. A change to how readiness is
read must keep the unknown state apart from `Some(false)`, or the setup offer flashes at every
opening.

## Where
- `crates/kchess-page-analysis/src/lib.rs`: `CLOUD_DELAY`, `AnalysisPage`
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::ask_cloud`, `AnalysisPage::engine_status`,
  `AnalysisPage::render_engine`
