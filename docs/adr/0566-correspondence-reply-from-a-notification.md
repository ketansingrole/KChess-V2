# 0566. A correspondence move typed in its notification is confirmed before it is sent

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A correspondence game's "your move" notification takes a typed move. A move typed into a system
notification is played without the board in sight, so a slip would be played unseen. A live game
has a clock and an opponent waiting, and is played on the board where both are in sight.

Lichess's list of ongoing games gives only the board's placement, not a full FEN: no side to
move, castling rights, en passant square or move counters. The game can also move on, or come back
to the same position, between the notification and the player's answer.

## Decision
- Only correspondence games are offered a reply from their notification; live games are not.
- The typed move (SAN or UCI, read as the move box reads it) must be legal in the listed position.
  It then comes back as a second notification, "Play ... against ...?", with Play and Cancel, so
  nothing typed there is played before the player sees it.
- The confirmation is offered for the game's turn as the core reads it (`correspondenceTurn`: the
  moves played so far at that position on the account's move). The reply keeps that position
  (`fen`) and turn (`plies`), and the core sends the move (`playCorrespondence`) only while the
  game is still at that turn, so a game that moved on, even back to the same position, refuses it
  (see ADR 0110).
- A waiting reply is held under its confirmation's tag and taken on Play or Cancel, so it is
  answered once.
- The listed placement is completed into a full FEN on the player's move: the side to move is the
  player's colour, castling is allowed where king and rook still stand on their starting squares,
  with no en passant square and fresh counters. When that guess allows a castling the game no
  longer does, Lichess refuses the move, and the refusal is shown in the reply's notification.

## Consequences
A change must keep the confirmation step and the once-only take, and must keep sending the
confirmed `fen` and `plies` so the core can refuse a reply to a turn that has passed. The
completed FEN can wrongly allow a castling or miss an en passant capture; Lichess's refusal is the
safeguard, at the cost of a refused reply instead of a prevented one.

## Where
- `apps/gpui/src/notifications/move_reply.rs`: `Reply`, `position`, `read`, `hold`, `take`, `turn`, `send`
- `apps/gpui/src/notifications/mod.rs`: `your_move`, `answer_move`, `confirm_reply`, `confirm_move`
