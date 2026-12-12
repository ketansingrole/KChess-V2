# 0668. The analysis threat is the best line after a null move, searched as a position of its own

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess shows the opponent's threat on the analysis board with X: what the other side would play
if the side to move passed. Chess has no pass, and a side in check cannot pass at all: swapping
the turn there gives a position where the king can be taken. The engine's evaluations are cached
by their context (the root FEN and the moves to the position), and the threat's position is not
reached by any of the tree's moves.

## Decision
- X toggles the threat, as on Lichess (`AnalysisPage::toggle_threat`), unless the engine is
  hidden.
- The threat's position is the shown one with the other side to move (`threat_fen`, a null move);
  there is none in check, and the engine then searches the shown position.
- The engine searches the threat's position with no history: its context is its own FEN and no
  moves (`AnalysisPage::engine_context`), so its cached evaluations never stand for the shown
  position's.

## Consequences
A change to the threat must keep it off positions in check and keep its cache entry apart from the
shown position's; a search sent with the tree's moves would mix the two.

## Where
- `crates/kchess-page-analysis/src/position.rs`: `threat_fen`, `AnalysisPage::threat_position`,
  `AnalysisPage::engine_fen`, `AnalysisPage::engine_context`, `AnalysisPage::toggle_threat`
- `crates/kchess-page-analysis/src/engine.rs`
- `crates/kchess-page-analysis/src/input.rs`
