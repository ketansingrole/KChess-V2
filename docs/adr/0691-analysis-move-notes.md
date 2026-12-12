# 0691. A move's notes sit under the move list and show its comment without the commands it keeps

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Annotating a move (a comment and a glyph such as `!` or `?`) should never mean leaving the board.
A move's PGN comment also carries commands that are not prose: a game's clock times
(`[%clk …]`) and the arrows and circles drawn on the board.

## Decision
- The notes (the comment field and the glyph toggles) are drawn right under the move list, in the
  same tool, and the comment shows in the move list too. `C` or the move list's menu opens and
  focuses the field (`focus_notes`).
- The field shows the comment as a reader sees it (`shown_comment`, the text without commands);
  the clock is shown beside the move instead. Typing replaces only the text and keeps the commands
  (`analysis_tree::with_comment_text`), and drawing replaces only the shapes
  (`analysis_tree::with_comment_shapes`).

## Consequences
A comment's clock and shapes survive any edit of its text, and its text survives any drawing. The
field compares what is typed with the shown comment, not the raw one, to tell a change.

## Where
- `crates/kchess-page-analysis/src/notes.rs`: `AnalysisPage::render_notes`, `AnalysisPage::shown_comment`, `AnalysisPage::write_comment`, `AnalysisPage::save_drawn`, `AnalysisPage::focus_notes`
- `crates/kchess-page-analysis/src/view.rs`
- `crates/kchess-domain/src/trainer/analysis_tree.rs`: `with_comment_text`, `with_comment_shapes`
