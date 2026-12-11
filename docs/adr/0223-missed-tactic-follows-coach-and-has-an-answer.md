# 0223. The tactic behind a mistake is read in the coach's order, and counted only where there is an answer to practise

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Insights counts the kinds of tactic behind a player's mistakes and blunders, and Practice drills
them. A count is only useful if every kind counted can be drilled, and if it agrees with the
sentence the review shows for the same move. A review made from Lichess's own analysis carries
scores without a search depth, and may carry no engine line for the move or the reply.

## Decision
- `MissedTactic::of` reads a move's facts in the order `coach::reason` words them: a mate allowed,
  then a mate missed, then what the opponent's reply wins, then what the better move would have
  won. Material the reply wins with no named tactic is no tactic missed, and no better line
  explains it.
- A move has an answer to practise (`has_answer`) only when its engine move differs from the one
  played and comes from a deep enough search: depth `DRILLABLE_DEPTH` (10) or more for KChess's own
  analysis, any depth for Lichess's analysis, and always for the endgame tablebases. A shallow
  engine score is no answer to drill.
- A mistake drill is made only from such a move, and `missed_in` counts the tactics of only such
  moves, so every kind Insights counts can be practised.
- The best line and the reply line may be empty, as when Lichess did the analysis; the facts are
  then read from what there is.
- A variant's review names no tactic.

## Consequences
Changing the order in `MissedTactic::of` without `coach::reason`, or the depth floor without both
the drill builder and Insights, makes a counted kind disagree with the review's words or leaves a
counted kind without a drill.

## Where
- `crates/kchess-domain/src/tactics.rs`: `MissedTactic::of`, `has_answer`, `missed_in`,
  `missed_at`, `move_facts`
- `crates/kchess-domain/src/coach.rs`: `reason`
- `crates/kchess-core-store/src/store/library.rs`
- `crates/kchess-core-store/src/store/insights.rs`
