# 0697. The game database's scale test runs by hand on a real Lichess file and samples memory beside each import phase

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
How the game database holds up at scale (import time, file size, tree lookups and searches) can
only be measured on a real file of millions of games, which neither CI nor a normal test run has.
Lichess's monthly database files are `.pgn.zst`; monthly files can be concatenated into one,
since zstd frames simply follow each other. Each Lichess file starts with a skippable frame
(magic `0x184D2A5?`, a 4-byte length, then its payload) before the first frame of text.

On macOS the resident size counts memory that the process freed but malloc keeps for reuse, so
it overstates what an import holds. The `footprint` tool reports what the process holds without
it, on a line such as `zsh [91370]: 64-bit    Footprint: 1920 KB (16384 bytes per page)`, its
unit KB, MB or GB.

## Decision
`gamedb_scale` is ignored by default and runs only when `KCHESS_GAMEDB_SCALE` names a `.pgn` or
`.pgn.zst` file (its profile in `KCHESS_GAMEDB_SCALE_DIR`, else the current folder):
`cargo test --release -p kchess-core-gamedb --test gamedb gamedb_scale -- --ignored --nocapture`.
While the import runs, it prints the process's memory every five seconds beside the import's
latest progress phase: the resident size from `ps`, and on macOS the footprint read from
`footprint`'s `Footprint: <value> <unit>` line (zero where the tool is missing). It then prints
the file's size by table, how many tree rows count one game, none or more, and percentiles of
tree lookups and searches. The sample is drawn with `kchess_testkit::random::Rng` seeded 7; the
test has no generator of its own, so two runs sample the same positions and players.

`gamedb_sample` (`KCHESS_GAMEDB_SAMPLE`) prints the start of a `.pgn.zst` file's text, skipping
Lichess's leading skippable frames before decoding.

## Consequences
The numbers are read by a person, not asserted: a change to the import, the tree or the searches
should be measured with it on a real file before and after. Changing the seed or the sample counts
makes runs incomparable with earlier ones. A change to `footprint`'s output line reads as zero.

## Where
- `crates/kchess-core-gamedb/tests/gamedb/gamedb_scale.rs`: `gamedb_scale`, `gamedb_sample`, `percentiles`
- `crates/kchess-testkit/src/random.rs`: `Rng`
