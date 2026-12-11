# 0451. Offline puzzles are picked at random in Rust over seeks of the rating index, never by SQL `RANDOM()`, `COUNT`, `OFFSET` or a sort

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The offline puzzle database holds a sample of Lichess's puzzle file, indexed only by rating
(`idx_puzzles_rating`). Ordering by SQL `RANDOM()`, counting a range, walking it with `OFFSET` or
sorting it all leave that index and scan the table. A theme is a whole token of a row's themes or
opening keys, but `LIKE` treats `_` as a wildcard and opening keys are full of underscores, and a
longer key may start with a shorter one (`Kings_Gambit_Accepted_Other`). Without a prefilter in
SQLite, a rare theme transferred 5,000 non-matching rows to be filtered in Rust. The sample is
thin at the ends of the rating scale.

## Decision
- The caller supplies the randomness as `random`, a function returning values in `[0, 1)`: the
  puzzle service a real one (`random`), tests a seeded one (`seeded`). No SQL `RANDOM()` is used,
  so the indexed plans stay the same.
- `query_puzzles` reads at most `CANDIDATE_CAP` rows of the rating range straight off the index,
  without a sort, and shuffles them in Rust (`take_random`, a partial Fisher-Yates).
- A theme is prefiltered in SQLite by matching the space-padded `ANGLES` with `LIKE`; `has_theme`
  then decides exact whole tokens. When a rare theme in a wide range leaves fewer than `count`,
  `query_puzzles` tops up with pivot seeks: a random rating splits the range into two index-range
  scans of at most 8 rows each.
- `pick_window` picks a ladder step the same way, from one rating window with a random pivot.
  `query_ladder` widens the window (30, 80, 200, then 500 points) until it finds a puzzle the
  ladder has not used yet.

## Consequences
A query added here must keep to index seeks on `rating`: no `ORDER BY`, `COUNT`, `OFFSET` or
`RANDOM()`. `has_theme` must stay the authority on theme matches, since `LIKE` over-matches.

## Where
- `crates/kchess-core/src/puzzles/queries.rs`: `query_puzzles`, `query_ladder`, `pick_window`, `take_random`, `has_theme`, `ANGLES`, `CANDIDATE_CAP`
- `crates/kchess-core/src/puzzles/mod.rs`: `random`
