# 0182. A panel beside a board ends level with the board's column

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`PlayLayout::panel_height` adds two player lines to the board, whatever the column holds. Pages
without player lines that used it got a panel running past the column; a panel as tall as the
board alone stopped short of the move box.

## Decision
A game's board, between two player lines, sizes its panel with `panel_height`, which ends with the
lower line. Every page without player lines sizes with `board_and_panel` (or
`board_and_panel_beside`), passing exactly what its column holds besides the board: a puzzle
board's rows (`PuzzleBoard::around`), the move box's row, or nothing for a bare board. When the
panel is stacked under the board it takes its own height.

The analysis board sizes its panel itself (`AnalysisPage::panel_height`): from
the board's top to the bottom of the move box under it. The row of won material above the board
is the board's alone, so the panel starts below it (its top margin is `MATERIAL_ROW` plus the
stack gap). In a window too short for that height the panel scrolls, rather than let the move
list cover the controls under it.

The player line's height and the gap between the player lines and the board
(`kchess_ui::widgets::PLAYER_LINE`, `STACK_GAP`) live in `kchess-ui`, not beside
`kchess_ui_board::widgets::player_line` that draws them, so `play_layout` in `kchess-ui-nav` sizes a
board without depending on the board crate.

## Consequences
A page that adds or removes a row around its board must change what it passes as `around`, or its
panel no longer ends level with the column.

## Where
- `crates/kchess-ui-nav/src/play_layout.rs`: `PlayLayout::panel_height`,
  `PlayLayout::board_and_panel`, `PlayLayout::board_and_panel_beside`
- `crates/kchess-ui-board/src/puzzle_board.rs`: `PuzzleBoard::around`
- `crates/kchess-page-analysis/src/view.rs`: `AnalysisPage::panel_height`, `AnalysisPage::board_size`, `AnalysisPage::render_panel`
- `crates/kchess-ui/src/widgets/mod.rs`: `PLAYER_LINE`, `STACK_GAP`
- `crates/kchess-ui-board/src/widgets/players.rs`: `player_line`
