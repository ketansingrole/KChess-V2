# 0299. A correspondence move waits for Confirm, and a premove is allowed on the player's own turn

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A move sent in a Lichess correspondence game cannot be taken back. Lichess's board passes the turn
to the opponent before the player's move comes back from Lichess, so the board shows the player's
own turn for a moment after they have moved.

## Decision
- A move made on the online board is held (`Pending`) for Confirm when `confirmCorrespondence` is
  on in a correspondence game, or when every move is to be confirmed (`OnlinePage::board_move`).
  It is sent by `OnlinePage::confirm_move` or dropped by `OnlinePage::cancel_move`.
- A held move lasts only while the game is where it was made: a move from Lichess, another game,
  the game's end or looking back at earlier moves drops it (`OnlinePage::redraw`).
- Premoves are allowed whenever the player can play, the setting is on, no move is held and the
  game is not correspondence: on the opponent's turn, and on the board's own turn once the
  player's move is on it.

`BoardState::premove` names the side that may queue a move while the other side
is to move, and is set on both turns where premoves are on, because the board passes the turn as
soon as the player moves.

## Consequences
A held move must be checked against the game, its move count and the ply looked at each time the
board is drawn, or a stale move could be sent into a later position. Allowing premoves only on the
opponent's turn would lose a premove made right after the player's own move.

## Where
- `crates/kchess-page-online/src/lib.rs`: `Pending`, `OnlinePage::board_move`, `OnlinePage::confirm_move`, `OnlinePage::cancel_move`, `OnlinePage::redraw`
- `crates/kchess-contracts/src/setting_key.rs`: `ConfirmCorrespondence`
- `crates/kchess-ui-board/src/board/state.rs`: `BoardState::premove`
