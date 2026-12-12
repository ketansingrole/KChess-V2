# 0910. The explorer hands its replaying threads 1,024 games at a time, as measured

Status: Accepted, 2026-12-12.

## Context
A filtered lookup in a game database replays the games that pass the filter. `by_index` reads
them in one query and hands them to the replaying threads in batches; `in_file_order` gives each
thread stretches of the file and checks for a dropped lookup once per batch. The batch held
1,024 games, a size nobody had measured against handing work over, keeping the cores evenly
busy and noticing a dropped lookup.

Measured on 2026-12-12 (release build, Linux, 4 cores) with `gamedb_explore_scale` on 300,000
synthetic games (six common openings, then legal moves to 40–140 plies, Elo 1400–2850, years
1990–2026). Fifteen filtered lookups at the start, after 1.e4 c5 and in the Najdorf, matching
445 to 300,006 games each; the best of three runs of each, summed:

| Batch  | Sum of the fifteen lookups |
| -----: | -------------------------: |
| 64     | 261 ms                     |
| 256    | 270 ms                     |
| 1,024  | 239 ms                     |
| 4,096  | 257 ms                     |
| 16,384 | 287 ms                     |

Two runs at one size differ by up to 13%, so only the ends stand out: very small batches pay
for handing over, very large ones leave cores idle on lookups of a few thousand games. Replaying
300,000 games to the tree's depth took about 34 ms on 4 cores, so a batch of 1,024 is about
half a millisecond of one core's work: a dropped lookup stops within that.

## Decision
`BATCH` stays 1,024 games, now from this measurement.

## Consequences
A machine with many more cores splits a small lookup into fewer batches than it has cores;
measure again with `gamedb_explore_scale` before changing the size for it.

## Where
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `BATCH`, `by_index`, `in_file_order`, `readers`
- `crates/kchess-core-gamedb/tests/gamedb/gamedb_explore_scale.rs`
