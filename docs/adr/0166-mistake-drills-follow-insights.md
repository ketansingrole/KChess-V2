# 0166. Mistake drills name tactics as Insights counts them, and a tactic adds at most 30 at a time

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Insights counts the missed tactics behind mistakes and blunders, and leaves out a review that
cannot be analysed. Practising one tactic from Insights turns those reviews into drills; the drill
library is bounded (`MAX_MISTAKES`), so adding many at once pushes older drills out.

## Decision
`drills_from` names a tactic only for mistakes and blunders, and `practise_tactic` leaves out (and
logs) a review that does not read or cannot be analysed, as Insights does, so the drills offered
match the count the player clicked. One practice adds at most `TACTIC_DRILLS` (30) new drills,
newest games first; drills already saved for those positions learn their tactic instead of being
added again. A variant game's drills are replayed and played by its variant's rules.

## Consequences
A change to how Insights counts tactics or skips reviews must change `drills_from` and
`practise_tactic` with it.

## Where
- `crates/kchess-core-store/src/store/library.rs`: `practise_tactic`, `drills_from`, `TACTIC_DRILLS`, `Found`
- `crates/kchess-core-store/src/store/insights.rs`: `reviewed_games`
