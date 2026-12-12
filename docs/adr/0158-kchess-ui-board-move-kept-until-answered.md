# 0158. The board keeps the player's move until the page answers it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Chessground shows the player's own move at once, before the server's next state. A page may
draw again before it has the player's move (an engine's arrows change, say), handing the board
the position the move was made on; taking the move back then makes it flicker off and on.

A wrong puzzle move leaves the position as it was, so `set_state` sees no change and only
`ChessBoard::undo_move` puts the landed piece back; with no puzzle on the board the redraw sends
no state at all, so the move is taken back the same way.

With no diagram set up on the Books page's board, the board has already played the player's move
and nothing answers it, so `BooksPage::play` takes it back with `ChessBoard::undo_move`.

## Decision
`ChessBoard` keeps what it shows (`state`) apart from the page's last state (`given`) and the
move it played and the page has not answered (`landed`). `ChessBoard::set_state` ignores a state
equal to `given`; a state with the same FEN, side to move and premove side keeps the move on
the board; the same position with another turn is the page refusing it, and the move goes. The
player's own move is already on the board, so it does not slide again. `ChessBoard::undo_move`
puts the pieces back for a refusal `set_state` cannot see, when the position did not change.

## Consequences
Pages must send a new state to answer or refuse a move, or call `ChessBoard::undo_move`.
Comparing states must cover every field a page uses to refuse a move.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `ChessBoard::set_state`, `ChessBoard::undo_move`
- `crates/kchess-ui-board/src/puzzle_board.rs`: `PuzzleBoard::on_move`
- `crates/kchess-page-analysis/src/practice.rs`: `practice_attempt`
- `crates/kchess-page-books/src/study.rs`: `BooksPage::play`
- `crates/kchess-page-computer/src/state.rs`: `ComputerPage::put_back_refused_move` (a move
  refused while it is still the player's turn redraws the same position, so
  `ChessBoard::undo_move` puts the piece back)
