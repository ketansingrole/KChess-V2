# 0597. The analysis move list is a scoresheet, its variations in blocks under the row they branch from

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The analysis page's move list has to show a game tree: the main line, comments on moves, and
alternatives that branch off at any move, nested to any depth. The game pages already show a
main line as a scoresheet of numbered rows. Lichess's analysis board shows a tree by breaking
the main line after a move that has a comment or alternatives, and showing those in a block under
it. ChessBase marks a game's novelty, the first move the databases have not seen, with an N.

A game tree can hold two siblings with the same move. When the variation drawer decided whether
a move was its parent's main child by comparing moves, the second such sibling was taken for the
main move, and its parent's alternatives, itself among them, were drawn again without end.

## Decision
- The main line is the game pages' scoresheet: numbered rows of White's and Black's moves. A
  move's comment and the alternatives to it end its row, in a block under that row; the line
  resumes on a row of its own, with "…" in White's place when Black moves next.
- Each alternative in that block is a line of its own, indented under the row: its moves run on,
  its comments in their flow, the alternatives to its moves in brackets after them.
- The novelty's move carries an N after its SAN, as ChessBase marks one, and its name says it is
  the novelty.
- A move's own annotation glyph takes the place of the review's label on it.
- Whether a move is its parent's main child is decided by the node's identity (`std::ptr::eq`),
  never by its move.

## Consequences
A change to how a variation finds its parent's main move must compare nodes, not moves, or a
tree with two siblings of one move draws forever. The scoresheet's rows are counted as they are
drawn, for their stripes, so a block between rows does not shift the striping.

## Where
- `crates/kchess-page-analysis/src/tree_view.rs`: `TreeView::sheet`, `TreeView::interruption`,
  `TreeView::line`, `TreeView::dress`
