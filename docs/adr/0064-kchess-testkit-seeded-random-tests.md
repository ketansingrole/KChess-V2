# 0064. Random tests run fixed seeds with a SplitMix64 generator, replayable by SEED

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Seeded random tests make random changes over many seeds and check what must hold after each, as
Zed runs its `random_*` tests (`#[gpui::test(iterations = ...)]`), but for code without GPUI. A
failure must never be a fluke of one machine.

## Decision
Every run tries seeds 0 up to the test's count (or `ITERATIONS`); `SEED=<n>` replays one alone, and
a failure names its seed. The generator is SplitMix64, so the same seed gives the same choices
everywhere. Tests whose code runs on GPUI use GPUI's own (`#[gpui_kit::test(iterations = ...)]`
with an `StdRng` argument), which also shuffles task order under the same `SEED`.

## Consequences
`Rng` must stay deterministic across platforms; its test checks SplitMix64's published outputs.

## Where
- `crates/kchess-testkit/src/random.rs`: module docs
- `crates/kchess-testkit/src/random.rs`: `Rng`
- `crates/kchess-domain/tests/random_tree.rs`: `random_edits_keep_the_tree_sound_and_its_pgn_whole`
  (the analysis tree under random edits: moves added anywhere, lines deleted and promoted,
  comments and annotations written, checked after every edit; `SEED=<n> cargo test -p
  kchess-domain --test random_tree` replays a failure)
