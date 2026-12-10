# 0085. A square is read as the silhouette of what differs from its own colour, compared with the bundled pieces drawn the same way

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A picture of a board carries more on its squares than pieces: the next square's colour where
the board is placed a pixel or so off, coordinate labels in the edge squares' corners, a
highlighted last move, see-through arrows and marked squares a website lays over the board, a
compressed picture's specks and ringing, and, on a textured (printed, one-bit) picture, the
texture's lines, which survive averaging unevenly. What each of these does:

- A neighbour's colour reaches into a cell by a pixel when the board is placed a pixel off, and
  by half the width a textured picture was averaged over. A large piece reaches into the band
  inside a square's edges, so the band's typical stray (the grain) is its 60th percentile, not
  its largest.
- A highlighted last move makes a few squares stray from the two board colours.
- On a textured picture, averaging lets a large piece, and next to the frame the frame, reach
  into a square's band; a printed diagram highlights no square. What averaging leaves of the
  texture varies across a square more slowly than one band shows. The texture's darkest shade
  is taken low in the bands (the 5th percentile), since a little of them is a large piece.
  Where the texture's lines are unevenly spaced (a one-bit picture's lines a pixel thicker here
  and there), averaging leaves strips that are long and thinner than the averaging width;
  anything drawn on a square is wider somewhere. Drawn ink is darker than the paper, and
  lighter than the square only where an outline encloses it (a white piece's inside). The
  texture's lines may touch a piece's outline, but the paper between them reaches the square's
  edges, past the corners of the texture's diagonal lines; an outline is darker than the
  texture around it, where a gap in the texture is enclosed by the texture's own lines.
- A piece stays inside its square; an overlay (an arrow, a marked square's tint) crosses the
  line between a light and a dark square, showing each through it in the same share. Over a
  pixel pair either side of the line, `pixel = square + alpha * (colour - square)`, so their
  difference is the squares' own times `1 - alpha`. An overlay crosses the line as a band the
  same all the way across; a piece's edge reaching over the line crosses it at a pixel or two,
  blended differently at each. An arrow two squares long and a sixth of a square wide crosses
  lines for about a third of a square's side. A website's arrows come in a few colours. An
  arrow's edges blend into the square, and where two arrows of one colour cross the overlay is
  laid twice.
- Coordinate labels sit in the same corner of the squares along one edge. Along an edge full
  of pieces a label touches the piece beside it. A label's colour differs on light and dark
  squares, each drawn to show on its own, and its antialiased edge blends it into the square.
- A few stray pixels (a compressed picture's ringing) move a piece's bounds, and so how its
  shape is scaled, more than anything else.
- In coordinates, the rank "8" is the digit with two holes and the "1" the narrowest by far;
  the file "a" has a hole and the "h" none. Coordinates printed beside the board stand alone,
  apart from the frame's line, the board and the page beyond.

## Decision
`squares` reads each of the 64 cells on its own:

- A cell's colour is the median of a band from `inset` (3% of the cell, at least a pixel, plus
  half the averaging width) to 6% further in, and its grain that band's 60th-percentile stray.
- The board is checkered when at least 58 of 64 squares are nearer their parity's colour than
  the other's and the median stray is under 0.3 of the colours' contrast (at least 16 apart).
- On a textured picture (`even_out`), every square takes its parity's typical colour, a grain
  measured over all its parity's bands at once, and a floor at their 5th-percentile shade;
  brightness is read as ink against paper on the picture before averaging (`crisp`), and
  `enclosed` adds paper shut in by a dark outline, flooding from within `inset` of the edges.
  Parts no wider than half the averaging width anywhere are dropped.
- A pixel differs from its square when it is past `DIFFERENT` (24) or three times the grain
  plus 10, leaving out the outermost `inset` pixels, a label's colour along the way from the
  square's colour (under 28), the square under an overlay or two (within `OVERLAID`), and pixels
  with no differing neighbour.
- Overlays are found on board lines whose squares are at least 20 apart: pixel pairs with alpha
  0.15 to 0.95 and under `OVERLAID` unexplained, kept in runs of at least `BAND` (3) agreeing
  pairs; the most-agreed colours, up to `MOST_OVERLAYS` (4), each with at least `AGREEING`
  (0.15) of a square's side of pairs. A pixel is under an overlay at any share from none to
  `2 - alpha`.
- Labels are marks alone in the same corner (the outer 36% each way) of at least three squares
  along one edge; along an edge full of pieces, the pixels of a known label colour in that
  corner; each square is given the label colour furthest from its own.
- The silhouette is what the square's colour does not reach from the edges, outlines filled
  in, less marks: parts under `MARK_AREA` (1.2%), in a corner, or a strip under 10% thick
  within 15% of an edge, and parts under a fifth of the largest. Under `PIECE_AREA` (3%) the
  square is empty. Its bounds are trimmed of outer rows and columns holding under 1.5% of it.
- It is compared with the bundled pieces drawn the same way on a `FEATURE` (24) grid: shape,
  brightness inside it, and height and width on the square. `inkiness` tells black from white
  as the share of ink among pixels an outline's width (4% of the cell) deep in ink or light,
  ink being darker than halfway from the piece's darkest (5th percentile) to the square.
- Which way up the board is comes from the coordinates' holes and widths (`ranks_vote`,
  `files_vote`), in the edge squares or printed around the board (`glyph`, ink 60 from the
  margin's colour, marks touching the region's edges left out).

## Consequences
Each threshold answers one of the effects above; a change to one is measured with the picture
sweep ([0070](0070-kchess-ui-reader-picture-reading-measured.md)). Reading a square by
silhouette ties recognition to the bundled piece sets: a new set is drawn through the same
`Cell` path to become a reference. `parts` reads a square grid, so `glyph` pads its region to a
square as wide as its longer side, and `holes` pads a mark's bounds by a pixel all round so the
part holding index 0 is the outside.

## Where
- `crates/kchess-recognise/src/squares.rs`: `Cell`
- `crates/kchess-recognise/src/squares.rs`: `inset`
- `crates/kchess-recognise/src/squares.rs`: `checkered`
- `crates/kchess-recognise/src/squares.rs`: `even_out`
- `crates/kchess-recognise/src/squares.rs`: `overlays`
- `crates/kchess-recognise/src/squares.rs`: `beneath`
- `crates/kchess-recognise/src/squares.rs`: `differing`
- `crates/kchess-recognise/src/squares.rs`: `enclosed`
- `crates/kchess-recognise/src/squares.rs`: `labels`
- `crates/kchess-recognise/src/squares.rs`: `off_the_way`
- `crates/kchess-recognise/src/squares.rs`: `trimmed_bounds`
- `crates/kchess-recognise/src/squares.rs`: `silhouette`
- `crates/kchess-recognise/src/squares.rs`: `inkiness`
- `crates/kchess-recognise/src/squares.rs`: `ones_at_bottom`
- `crates/kchess-recognise/src/squares.rs`: `glyph`
