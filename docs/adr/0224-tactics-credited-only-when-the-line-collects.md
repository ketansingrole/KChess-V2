# 0224. A tactic is named only when the engine line goes on to collect from it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Reviewed games, puzzles, Insights and Practice explain a move by the material an engine line wins
and the tactic that wins it. The line is the proof; the explanation only names it. A pattern that
stands on the board but that the line ignores (a pin it never exploits, a second target it never
takes) is not a fact a person can check against the moves. An engine's principal variation also
runs past what the position is about: its far moves are the horizon, not the combination.

## Decision
- Only standard chess is read; a variant's position yields no facts.
- A line is read for at most `LINE_PLIES` (10) plies, enough for a combination and short of the
  engine's far horizon. The number was chosen, not measured.
- Material is counted only once settled, in pawns: when the line ends on the favoured side's
  capture and the other side could still answer on that square, that last capture is not counted,
  because the line has not shown the recapture.
- A line that ends in mate is about the mate alone: it carries no material and no tactics,
  whatever fell on the way.
- A fork is credited only when one of its targets is then taken, a pin only when its pinned piece
  is then taken, and either only when the line gains material. A fork target is a piece that is
  not a pawn and is the king, bigger than the attacker, or undefended. A pin is through one enemy
  piece to the enemy king, or to a queen worth more than the piece in front.
- A fork or pin speaks for the piece it won, so it is listed before, and replaces, a hanging
  piece. A piece counts as hanging only when it is the favoured side's first capture in the line's
  first two plies, is not recaptured on its square by the next move, and the line's gain is at
  least its value; later captures belong to the combination, not to a loose piece.

## Consequences
Explanations stay quieter than the board: a real but unexploited pattern is never named. Changing
`LINE_PLIES`, the settled-gain rule or the order of fork, pin and hanging piece changes what
every review, puzzle clue and Insights count says, and the tests in the module pin each rule.

## Where
- `crates/kchess-domain/src/tactics.rs`: `LINE_PLIES`, `line_facts`, `settled_gain`, `hanging`,
  `real_targets`, `fork`, `pins`, `pin`, `LineFacts`
