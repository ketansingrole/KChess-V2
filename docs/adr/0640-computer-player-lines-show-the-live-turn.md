# 0640. On the computer page, the running clock shows the live game's turn, and the avatar's outline only in an untimed game

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The computer page's player lines show each side's avatar, name, material and clock. The player
can look back at an earlier move while the game goes on; the clocks show the time left now, not
at the move looked at. A running clock already says whose turn it is. The opponent's level
picker sits on its line in a 236-pixel trigger, but a level's full label is a name and a rating
("International Master · ~2400").

## Decision
- `ComputerPage::clock_lit` lights the clock of the live game's side to move, whichever move is
  looked back at, and only while a timed game is unfinished.
- `ComputerPage::render_board_column` and `ComputerPage::render_opponent_identity` outline the
  avatar of the side to move (of the position shown) only in an untimed game.
- The level picker's menu is 260 pixels, wider than its trigger, so every level's name and rating
  show in full.

## Consequences
Lighting the clock from the move looked at would light a clock that is not running. Showing the
outline in a timed game would say the turn twice. A longer level label needs the menu widened.

## Where
- `crates/kchess-page-computer/src/draw.rs`: `ComputerPage::clock_lit`,
  `ComputerPage::render_board_column`, `ComputerPage::render_opponent_identity`
- `crates/kchess-ui-board/src/widgets/players.rs`: `avatar`
