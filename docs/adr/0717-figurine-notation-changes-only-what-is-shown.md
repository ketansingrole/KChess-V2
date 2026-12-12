# 0717. Figurine notation changes only what is shown, drawing the board's piece set in the text's colour

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's piece notation setting writes moves either with letters (Nf3) or with figurines, the
piece drawn in place of its letter. Screen readers, copied PGN and typed moves need the letters:
a figurine is a picture, not text another program or a person can read back. A figurine set in
a row of text has to sit at the text's size and in its colour.

## Decision
- With `figurineNotation` on, each piece letter of a move as shown (K, Q, R, B, N, a promotion's
  and a drop's too, "e8=♕", "♘@f7") is drawn as that piece of the board's piece set; squares,
  captures and checks stay text. Off, the move is shown as written.
- Only what is shown changes: accessible names, copied PGN and typed moves keep the letters.
- The figurine is the set's black piece as a silhouette, in the colour of the text it stands in
  (the body text's by default, another through `Figurines::in_color`).
- Its side, `FIGURINE_SIDE` (15 px), is the height of a capital letter at the move list's text
  sizes.

## Consequences
A new place that shows a move draws it through `shown` with `figurine`, and keeps the SAN letters
in anything read aloud, copied or typed. A move list at another text size needs another side.

## Where
- `crates/kchess-ui-board/src/notation.rs`: `Figurines`, `figurine`, `shown`, `FIGURINE_SIDE`,
  `split_piece_letters`
