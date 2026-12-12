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
is made makes the promotion picker ask whatever the settings say (lila's `ctrlKey`). The player's
move lands at once and the turn passes, as Chessground's `baseUserMove` does: the move becomes the
last move, no king is in check, and nothing can move until the server confirms or undoes it,
though a premove can be queued at once. A move played while a slide is still running (the
opponent's move a premove answers) replaces that slide, as Chessground replaces its animation
plan. When Lichess's promotion picker asks, the pawn already stands on the last rank.

A left press follows Chessground's `startDragOrDraw`: it ends a drag or drawing already under way
and does nothing else, Shift starts a drawing, and otherwise it plays, premoves or picks up. A
press with nothing selected clears the drawings (`eraseOnMovablePieceClick`). Selection follows
`selectSquare`: the press picks up a piece of the side to move or to premove even when it has
nowhere to go. A release follows Chessground's `end`: a waiting premove goes (unless Settings'
premove queue is on, which keeps its line while a piece is picked up to add to it), and a drag
that left its square moves, premoves or lets go there. A piece pressed again, or dragged away and
back or off the board, is let go. Only a click-to-move slides its piece (`anim` wraps only
`selectSquare`); a dragged move lands where it was let go. While premoving with the queue, pieces
are picked where the queued premoves left them (`ChessBoard::planned`).

The squares a piece may be premoved to follow Chessground's `premove` with the requirements lila
adds (`ui/round/src/premove.ts`): a square is offered only when the move could still be legal
once the opponent has moved. What stands between the piece and its destination must be able to
be gone by its turn: at most one piece of each side, an enemy pawn there must be able to move off
the line, and a friendly piece there only counts as going if it is a pawn just pushed two squares
that an enemy pawn could take en passant. So a rook behind its own pawn offers nothing, and a
pawn offers a capture only where something could stand to be taken. A king on the e-file castles
two squares over or onto its rook; in Chess960 it castles by moving onto its rook wherever they
start; Antichess has no castling; in Atomic and Crazyhouse anything can happen to the squares
between, so every square the piece's moves reach is offered.

A drawing follows Chessground too. The square a drawing ends on snaps to the square on a queen or
knight line from its start (or the start itself) whose centre is nearest the pointer, in board
cells (`getSnappedKeyAtDomPos`), until the pointer leaves the board, after which it is the square
under the pointer. The brush follows `eventBrush`: with the right button, Shift or Ctrl draws
red, Alt or ⌘ blue, both yellow, else green; a Shift-drag of the left button draws green, or blue
with Alt or ⌘. Starting a drawing takes back a queued premove and lets go of the piece picked, as
`cancelMove` does; with Ctrl it only lets go of the piece. Drawing the same shape again takes it
off; the same squares in another brush recolour it.

## Decision
`ChessBoard` copies these rules: `DRAG_THRESHOLD` is 3 pixels and applies only after a
click-to-move (`ChessBoard::dragged`); `Drag` carries `again` and `left`; `apply_move` castles
and takes en passant as Chessground does; `ChessBoard::set_state` keeps a selection whose piece
may still move or premove; `ChessBoard::queue` replaces the waiting premove unless Settings'
premove queue is on, in which case premoves play first to first and one that can no longer be
played drops itself and all after it (`ChessBoard::play_queued`); `ChessBoard::ctrl` forces the
promotion picker. A premove's promotion picker stays while its premove waits.

`ChessBoard::moved` lands the player's move and passes the turn until the page's next position
confirms or undoes it; `ChessBoard::land` replaces a slide still running; `ChessBoard::play_move`
puts the pawn on the last rank before the promotion picker asks. A premove that promotes is settled
when it is queued, not when it plays: it becomes a queen at once where Settings say so (unless
Ctrl was held), or the picker asks then, while there is time (`ChessBoard::ask_pre_promotion`).

`ChessBoard::pointer_style` shows the pointing hand on a board the player can move or premove on,
as Chessground does for a `manipulable` board, the closed hand while dragging and the arrow
otherwise.

`BoardEvent::Move` reports the player's move in UCI, castling as the king onto
its rook or two squares as it was made, and a Crazyhouse drop as `N@f3`; pages read castling in
both forms.

`ChessBoard::press`, `ChessBoard::decide` and `ChessBoard::release` copy these steps;
`ChessBoard::cancel_gesture` ends a gesture under way.

`targets` weighs each square with `Mobility` (Chessground's `MobilityContext`) under the
variant's `PremoveRules` (`PremoveRules::of`).

`snapped` and `Drawing`'s `snap` copy the snapping; `drawing_brush` copies `eventBrush`;
`ChessBoard::start_drawing` clears the queue unless Ctrl is held; `toggle_shape` takes off or
recolours a shape drawn again.

## Consequences
A change to pressing, dragging, selection, premoves or the own-move preview must be checked
against Chessground's and lila's behaviour, not designed afresh. The board carries extra state
(`dragged`, `again`, `left`, `ctrl`, `queue_mode`) to match it.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `DRAG_THRESHOLD`, `Drag`, `apply_move`, `ChessBoard::set_state`, `ChessBoard::queue`, `ChessBoard::play_queued`
- `crates/kchess-ui-board/src/board/input/pointer.rs`: `ChessBoard::press`,
  `ChessBoard::cancel_gesture`, `ChessBoard::decide`, `ChessBoard::release`,
  `moved_far_enough_to_drag`, `pointer_tests`
- `crates/kchess-ui-board/src/board/input/moves.rs`: `ChessBoard::play_move`, `ChessBoard::land`,
  `ChessBoard::moved`, `ChessBoard::ask_pre_promotion`
- `crates/kchess-ui-board/src/board/view.rs`: `ChessBoard::pointer_style`
- `crates/kchess-ui-board/src/board/state.rs`: `BoardEvent::Move`
- `crates/kchess-ui-board/src/board/premove.rs`: `PremoveRules`, `Mobility`, `targets`
- `crates/kchess-ui-board/src/board/input/drawing.rs`: `Drawing`, `snapped`, `drawing_brush`,
  `toggle_shape`, `ChessBoard::start_drawing`, `ChessBoard::draw_to`
