# 0269. A board picture is read on this computer alone: grid, squares against drawn pieces, then a position the rules settle

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess reads a screenshot of a 2D board (from a website, an app, an e-book or a video) into a
position with no network and no model. A picture says nothing of whose move it is or of castling
rights, and it can be printed (a textured, one-bit diagram) or drawn in colour. Choices that
decide how it is read:

- More pixels than 72 a square tell no more about which piece stands there; a thumbnail's
  squares below 24 pixels are too small to read, so they are enlarged.
- Drawing every bundled piece set at a square's size is the costly step, and pictures of one
  size come in runs.
- Lines drawn between squares on a large board are wider than the gap an edge is passed over
  by, so they show as two weaker edges, one either side; passed over whole they show as one edge
  at the line's middle, half again as strong as both. On a textured picture the gap is already
  the texture's period, and an edge averaged over the period is a ramp that wide.
- On a printed diagram a piece mostly paper inside is White's however its outline is drawn,
  and a black piece is solid ink; much ink is no sign of Black's, since a small white piece's
  outline leaves little paper inside it. Drawn in colour, a black piece may be shaded grey, so
  this holds for a printed diagram alone.
- Coordinates printed in the edge squares, or around the board, say which way up it is more
  surely than where the pieces stand.
- Books print their diagrams from White's side, and in an endgame both kings may stand far up
  the board; a board on a screen is as often seen from Black's side.
- A printed diagram's dark squares are hatching, thin parallel lines on white; seen from further
  away they are a tone. A line drawn between pixels lands on either, so the spacing between lines
  varies by a pixel, and a texture's period may be a fraction of a pixel.

## Decision
`Recogniser::read_picture` reads in four steps:

1. `locate` finds the board by its squares' edges (`grid::candidates`) and keeps the first grid
   whose 64 squares alternate between two colours (`squares::checkered`). A printed diagram is
   found and read through its tone: the picture averaged over its texture's period
   (`texture::period`, `texture::smooth`), with edges passed over by half the period. Without a
   texture, grids are also sought past a gap two pixels wider; those replace the first when
   their best scores over 1.5 times as high, else join them.
2. Each square is resampled to `cell_size`, between `SMALLEST_CELL` (24) and `LARGEST_CELL`
   (72), and its silhouette read ([0091](0091-kchess-recognise-square-silhouettes.md)). On a
   printed diagram, paper is what is lighter than halfway between the two squares' tones, read
   on the picture before averaging.
3. `Recogniser::references` draws every bundled set's twelve pieces at the square's size over
   the square's colour and reads them the same way; `Recogniser::art` keeps the drawings of the
   last `KEPT_SIZES` (3) sizes. `read_squares` compares each square with the references for the
   nearest colour it has seen (a highlighted move or a textured board's patches add colours as
   they come), takes each piece's nearest drawing among the sets, then reads sprites together
   (`sprites::together`). On a printed diagram, a black piece's distance grows as its
   `squares::inkiness` falls below `BLACK_INK` (0.8), up to 1 at 0.3 below it.
4. `position::assemble` takes which way up the board is from coordinates
   (`squares::ones_at_bottom`, then `squares::margin_ones_at_bottom`), else from where the pawns
   and king stand, and settles doubtful squares without inventing pieces: one king a side, no
   pawn on the first or last rank. The side to move is White unless Black is in check, and the
   FEN allows castling wherever a king and rook stand on their starting squares.

A failure is a `Refusal` (`Unreadable`, `NoBoard`), never a panic.

- A square is doubtful when its nearest piece is further than `DOUBTFUL_BEYOND` (0.45) from
  every bundled one, or less than `DOUBTFUL_WITHIN_NEXT` (0.06) nearer than the next
  (`doubtful_ranking`).
- Without coordinates, `white_at_bottom` weighs where each side's pieces stand from the
  picture's top (pawn 1, king 1.5, others 0.2, in rows past the middle). With nothing to tell,
  White is at the bottom; on a printed diagram it stays there unless the pieces tell of White at
  the top by more than `PRINTED_WHITE_BELOW` (3) rows of a pawn.
- `settle` keeps one king a side (the likeliest; the others become their nearest allowed
  piece), gives a side without one its king from the piece that came closest to being it, turns
  a pawn on the first or last rank into another piece, and turns the least certain pawns past
  eight a side into another piece. A rule may only choose a piece at most `RULE_MAY_COST` (0.35)
  further than the nearest; a square a rule touches is doubtful whether or not it changed, and
  no piece is ever invented on an empty square.
- `texture::period` finds the dips in each row and column (a point at least `LEAST_LINE_DEPTH`
  (32) darker than the brightest each side, a flat bottom counted once at its start), counts the
  spacings up to `LONGEST_PERIOD` (32) pixels, takes the commonest spacing together with its two
  neighbours, and gives their mean as the period when the lines spaced so cover at least 0.15 of
  the picture. `texture::smooth` averages over a window that may be a fraction of a pixel wider
  than whole pixels, a pixel covered in part weighed in part (`box_line`).

## Consequences
A change to a threshold or step is measured with the picture sweep
([0070](0070-kchess-ui-reader-picture-reading-measured.md)), which holds what this reads on the
app's own pictures. A new piece set is drawn through the same path to become a reference.
Rasterising references costs time once per new square size, and memory for three sizes. The
side to move and castling are guesses the player can correct. A book says whose move it is in its
text, which is not read, so the Books page offers to switch the side to move of the diagram on
the board (`BooksPage::switch_side`). Switching clears the en passant square, since it belonged to
the side that was to move; a position the switch makes illegal is refused and the diagram stays
as it was.

## Where
- `crates/kchess-recognise/src/lib.rs`: `Recogniser::read_picture`
- `crates/kchess-recognise/src/lib.rs`: `locate`
- `crates/kchess-recognise/src/lib.rs`: `cell_size`
- `crates/kchess-recognise/src/lib.rs`: `KEPT_SIZES`
- `crates/kchess-recognise/src/lib.rs`: `LARGEST_CELL`
- `crates/kchess-recognise/src/lib.rs`: `SMALLEST_CELL`
- `crates/kchess-recognise/src/lib.rs`: `BLACK_INK`
- `crates/kchess-recognise/src/lib.rs`: `Recogniser::art`
- `crates/kchess-recognise/src/lib.rs`: `Recogniser::references`
- `crates/kchess-recognise/src/lib.rs`: `Recogniser::read_squares`
- `crates/kchess-recognise/src/lib.rs`: `Recognised`
- `crates/kchess-recognise/src/position.rs`: `assemble`
- `crates/kchess-recognise/src/position.rs`: `doubtful_ranking`
- `crates/kchess-recognise/src/position.rs`: `white_at_bottom`
- `crates/kchess-recognise/src/position.rs`: `PRINTED_WHITE_BELOW`
- `crates/kchess-recognise/src/position.rs`: `settle`
- `crates/kchess-page-books/src/study.rs`: `BooksPage::switch_side`
- `crates/kchess-recognise/src/texture.rs`: `period`, `dips`, `smooth`, `box_line`,
  `LEAST_LINE_DEPTH`, `LONGEST_PERIOD`
