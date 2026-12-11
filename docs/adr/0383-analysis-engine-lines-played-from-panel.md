# 0383. An engine line played from the panel sounds once, a threat is never played, and the cloud's play is its best move alone

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The engine panel lets a person play an engine line up to the move clicked, play the best move,
or play Lichess's cloud's best move. Playing a line puts several moves on the board at once, and
each move played sounds a clip. The threat shown (`threat_position`) is the opponent's best move
were it their turn, searched from a position that is not on the board. Lichess's cloud sends a
whole line, as many moves as it has.

## Decision
- `AnalysisPage::play_line` sets `quiet_moves` for every move but the last, so only the last
  move sounds (`AnalysisPage::play_move`).
- `AnalysisPage::play_best` does nothing while the threat is shown, and the threat's lines in
  `AnalysisPage::render_engine` cannot be clicked to play.
- The cloud line's "play" in `AnalysisPage::render_cloud_line` names the cloud's best move and
  plays that move alone (`play_line` up to index 0), not the whole line Lichess sent.

## Consequences
A change to playing lines must keep the burst of clips quiet, keep threat moves off the board,
and keep the cloud's play to the one move its label names.

## Where
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::play_line`, `AnalysisPage::play_best`,
  `AnalysisPage::render_engine`, `AnalysisPage::render_cloud_line`
- `crates/kchess-page-analysis/src/moves.rs`: `AnalysisPage::play_move`
