# 0157. The board's pointer, own moves and premoves behave as Chessground and lila do

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Players come to KChess from Lichess, whose board is Chessground inside lila. Hands trained there
expect the same feel: after a click-to-move, a press moves 3 pixels before it is a drag
(`draggable.distance`); after a dragged move, the next piece pressed lifts at once
(`autoDistance`, `stats.dragged`); a drag notices when the pointer has left the piece's square
(`keyHasChanged`); pressing a piece already selected lets go of it on release unless it was
dragged. Chessground plays the player's own move on its board before the server answers: a king
moved onto its own rook, or two squares from the e-file towards one, castles with the rook
landing beside it (`tryAutoCastle`); a pawn moving diagonally onto an empty square takes the
pawn beside it (`tryEnPassant`); a promotion puts the new piece down. It keeps a selection while
its piece can still move or premove, so a piece picked on the opponent's turn shows its moves
once the turn comes. On Lichess a new premove replaces the one waiting; holding Ctrl as a move
is made makes the promotion picker ask whatever the settings say (lila's `ctrlKey`).

## Decision
`ChessBoard` copies these rules: `DRAG_THRESHOLD` is 3 pixels and applies only after a
click-to-move (`ChessBoard::dragged`); `Drag` carries `again` and `left`; `apply_move` castles
and takes en passant as Chessground does; `ChessBoard::set_state` keeps a selection whose piece
may still move or premove; `ChessBoard::queue` replaces the waiting premove unless Settings'
premove queue is on, in which case premoves play first to first and one that can no longer be
played drops itself and all after it (`ChessBoard::play_queued`); `ChessBoard::ctrl` forces the
promotion picker. A premove's promotion picker stays while its premove waits.

`ChessBoard::pointer_style` shows the pointing hand on a board the player can move or premove on,
as Chessground does for a `manipulable` board, the closed hand while dragging and the arrow
otherwise.

`BoardEvent::Move` reports the player's move in UCI, castling as the king onto
its rook or two squares as it was made, and a Crazyhouse drop as `N@f3`; pages read castling in
both forms.

## Consequences
A change to pressing, dragging, selection, premoves or the own-move preview must be checked
against Chessground's and lila's behaviour, not designed afresh. The board carries extra state
(`dragged`, `again`, `left`, `ctrl`, `queue_mode`) to match it.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `DRAG_THRESHOLD`, `Drag`, `apply_move`, `ChessBoard::set_state`, `ChessBoard::queue`, `ChessBoard::play_queued`
- `crates/kchess-ui-board/src/board/input/pointer.rs`
- `crates/kchess-ui-board/src/board/input/moves.rs`
- `crates/kchess-ui-board/src/board/view.rs`: `ChessBoard::pointer_style`
- `crates/kchess-ui-board/src/board/state.rs`: `BoardEvent::Move`
