# 0179. Home's board card names its game as the game page and the Recent games row do

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The board card on Home names either the computer game left unfinished or the last game played.
The same games are named elsewhere: the game page names an unfinished game, and a row of Recent
games names a played one. A game against the computer can start from a set-up position, with
Black to move or at move 30, so counting moves from the usual start gives the wrong move number
and the wrong side to move.

## Decision
- An unfinished computer game is named as the game page names it: its variant first, when it is
  not standard chess, then the move number, your side and whose move it is.
- The move number and the side to move come from the position the moves reach from the game's
  set-up. When that position cannot be replayed, White is taken to move on even plies, counting
  from the usual start.
- The last game is named as its Recent games row says it: who won and against whom, then its
  variant when it has one, else its opening, while opening names are shown.

## Consequences
A change to how the game page or a Recent games row names a game changes Home's card with it.
A game whose moves cannot be replayed shows a move number counted from the usual start.

## Where
- `crates/kchess-page-home/src/lib.rs`: `continue_line`, `turn_and_move_number_reached`, `HomePage::last_game`, `variant_of`
- `crates/kchess-ui-board/src/game/view.rs`: `position_at`
