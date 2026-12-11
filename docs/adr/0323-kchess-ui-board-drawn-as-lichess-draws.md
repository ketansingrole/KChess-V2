# 0323. The board is drawn as Chessground draws it on Lichess

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Players come to KChess from Lichess, whose board is Chessground inside lila, and expect it to
look the same. Lichess sizes its coordinates at 8 pixels on a small board and 12 from a large
one up; it puts the rank labels in the top-right corner of the edge file and the file labels in
the bottom-left corner of the edge rank, each in the other square colour (`coords.squares` names
every square in its top corner the same way). Its promotion picker stands the pieces in a column
on the pawn's file from the last rank, each a grey disc the size of a square with its piece a
little smaller, over the board dimmed behind; pointed at, a disc turns square and orange and its
piece full size, and a press anywhere else closes it. Chessground draws the king in check in a
radial gradient clipped to its square, solid red to a quarter of the way out and fading to
nothing at 89% of the square's half-diagonal; keeps a faint `ghost` of a dragged piece on its own
square; draws the arrow being drawn (`current`) a little fainter and thinner; and fills a move
destination under the dragged piece, or under the pointer while a piece is selected
(`move-dest:hover`). lila shows the piece a promotion premove becomes faded on its square (an
auto shape). With Highlight off Lichess draws no last move, no check and no ghost, and in
blindfold play it hides the move dots too (`showDests`).

Lichess marks a checkmated king with a red "#" badge over its square's corner.
Chessground's arrows take a brush colour and opacity and a line width in 64ths of a square; on
the analysis board the best line is pale blue and bold (opacity 0.4, width 12) and the others
pale grey and thinner (opacity 0.35, width 9 less 2 per rank, at least 4).

Lichess marks a move glyph a player gives with "!" in green and "!?" in pink; the
glyphs a review also gives ("!!", "?!", "?", "??") take the review's own mark colours.

Chessground's move-destination dot is `radial-gradient(… 19%, … 20%)` over a square, whose
percentages run to the farthest corner, half the square's diagonal away; its mark on a square the
piece can take fills the corners outside a circle reaching 80% of the way to the corners. Its
circle is a ring 4/64 of a square wide whose stroke is centred 2/64 inside the square's edge. Its
arrow is one fill, so overlaps are not darker: a shaft with a round tail stopping 10/64 of a
square short of the target's centre, and a head 4 widths wide and 3 long whose point sits 0.95
widths past that end. Lichess draws every arrow and circle a little see-through so the pieces show
under them (`.cg-shapes { opacity: 0.6 }`). The check gradient is
`radial-gradient(ellipse at center, #ff0000 0%, #e70000 25%, transparent 89%)`, its ellipse
reaching the square's corners, darkening toward #a90000 as it fades.

## Decision
`ChessBoard` copies these: `coordinate_size`, `render_coordinates` and `render_square_names`
place and size the labels; `render_promotion` draws the picker; `render_check` uses
`check_rings`; `render_ghost`, `render_pre_promotion` and `shown_state` draw the ghost, the
promotion premove and the arrow being drawn (opacity 0.9, width 0.85 of a normal arrow); `render`
works out the hovered square and turns the dots off with Highlight off or in blindfold play.
Outside coordinates are centred on their squares in the board's gutter (see 0159).

`BoardState::of` puts the checkmate badge on the mated king; `Arrow` keeps
Chessground's colour, opacity and width in 64ths of a square, and `Arrow::brush` and
`Arrow::engine` use its brushes and the analysis board's sizes.

`glyph_look` shows "!" in `chess::good_move` and "!?" in Lichess's pink
`chess::interesting_move`, and the other glyphs as `classification_look` shows the review's
classification; any other glyph gets no badge.

`paint_dot` sizes the dot by `DEST_DOT_SHARE` (0.195 of the diagonal); `paint_corners` cuts the
corners with `CAPTURE_CIRCLE_RADIUS` (0.5657 of a side) and leaves out a corner that lies on the
board's rounded corner, where it would stand out past the board; `paint_circle` and `paint_arrow`
copy Chessground's sizes and multiply every shape's opacity by `SHAPE_OPACITY`. `check_rings`
stacks discs from the outermost in, each with the opacity that, over what the discs outside it
already cover, brings the gradient's value at that radius, then solid discs inside a quarter of
the way out brightening to #ff0000 at the centre.

## Consequences
A change to how the board looks must be checked against Chessground and lila, not designed
afresh. Its sizes and fractions are Lichess's, not KChess's spacing scale.

## Where
- `crates/kchess-ui-board/src/board/view.rs`: `coordinate_size`, `render_coordinates`, `render_square_names`, `render_promotion`, `render_check`, `render_ghost`, `render_pre_promotion`, `shown_state`, `render`
- `crates/kchess-ui-board/src/board/paint.rs`: `check_rings`, `DEST_DOT_SHARE`, `paint_dot`,
  `CAPTURE_CIRCLE_RADIUS`, `paint_corners`, `SHAPE_OPACITY`, `paint_circle`, `paint_arrow`
- `crates/kchess-ui/src/theme/chess.rs`: `promotion_disc`
- `crates/kchess-ui-board/src/board/state.rs`: `Arrow`, `Arrow::brush`, `Arrow::engine`, `BoardState::of`
- `crates/kchess-ui-board/src/analysis.rs`: `glyph_look`
