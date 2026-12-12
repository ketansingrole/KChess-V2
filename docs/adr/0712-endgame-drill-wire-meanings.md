# 0712. Endgame drills' wire types carry fixed meanings

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The endgame drill types in `crates/kchess-domain/src/training/endgames.rs` are read from
`crates/kchess-domain/data/training.json` and cross the wire (the contracts re-export
`EndgameGoal` and `SlippedTo`), and their doc comments were the wire schema's descriptions. What
each value means is not all in its name.

## Decision
- `EndgameGoal` is what a drill, or one of your endgames, asks of you: `win`, or `draw` (hold the
  draw).
- `SlippedTo` is what one of your endgames came to after your move let its goal go: `draw` (from a
  win) or `loss`. The tablebase scan (`scan`) reports a win that became a loss or a draw, and a
  draw that became a loss.
- `EndgameDrill::player` is the side you play.
- `Status` (from `evaluate`) is where a drill stands after its moves, played as UCI from its FEN:
  whether it is `over`, and once over whether it was a `success` for `player` and the drill's
  goal; the `title` and optional `detail` to tell the player; and the `turn` and `fen` after the
  moves. A draw by stalemate, insufficient material, repetition or the fifty-move rule succeeds
  only for a drawing goal.
- `san_from` is empty when the FEN is not a position.

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader in
the same change.

## Where
- `crates/kchess-domain/src/training/endgames.rs`: `EndgameGoal`, `SlippedTo`, `EndgameDrill`,
  `Status`, `evaluate`, `san_from`
- `crates/kchess-core-store/src/tablebase/slips.rs`: `scan`
- `crates/kchess-domain/tests/corpus/training.rs`
