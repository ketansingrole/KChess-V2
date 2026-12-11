# 0473. On the analysis board, only a move played or a step one move forward sounds, as on Lichess

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Players come from Lichess's analysis board and expect its sounds. There, a move played on the
board and a step one move forward play the move's clip; stepping back, jumping further, loading a
game, undo and deleting are silent. A clip on any other step would sound a move the board did not
just show being made. Lichess's analysis board also steps into the first variation with Shift →
and back out to where it branched off with Shift ←.

## Decision
- A move played (on the board, typed, spoken, from the explorer or the engine) sounds in
  `AnalysisPage::play_move`.
- `AnalysisPage::go_to` sounds only when the new path is the shown path plus one move: → or the
  wheel, "next", Shift → (`AnalysisPage::enter_variation`) or a click on the next move in the
  list. Going to the start or the end, a move elsewhere in the list, the review's graph, a loaded
  game, undo and deleting are silent.
- `AnalysisPage::load_line` opens a line at its end by setting the path itself, not through
  `go_to`: a loaded line of one move would otherwise count as a step forward and sound.
- Shift → and Shift ← (`crates/kchess-page-analysis/src/input.rs`) enter and exit a variation, as
  on Lichess.

## Consequences
A new way to move through the tree goes through `go_to` unless it shows a move being made; a new
way to load a position must not reach the board through `go_to`, or a one-move line sounds.

## Where
- `crates/kchess-page-analysis/src/moves.rs`: `AnalysisPage::go_to`, `AnalysisPage::play_move`,
  `AnalysisPage::load_line`, `AnalysisPage::enter_variation`, `AnalysisPage::exit_variation`
- `crates/kchess-page-analysis/src/input.rs`
