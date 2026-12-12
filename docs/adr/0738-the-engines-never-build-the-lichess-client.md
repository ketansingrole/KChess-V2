# 0738. The engines never build the Lichess client: `kchess-core` hands them what they need of it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`kchess-core-engine` named `kchess-core-lichess`, so the engines waited for Lichess to build and
rebuilt after every edit to it (measured 2026-12-04).
[0721](0721-shell-and-lists-build-beside-the-board.md) records the same for the shell and the lists
beside the board.

## Decision
What one core crate needs of another is handed to it by `kchess-core`, which sits over both, as a
trait or a closure: the engines reach Lichess's engine host through
`kchess_core_base::external_engine` ([0404](0404-lichess-engine-provider-serving.md)) and its
reviews through `engine::bridge::FetchLichess` ([0455](0455-review-scheduling.md)). The two crates
then build at once, and an edit to the second no longer rebuilds the first. `APART` lists each such
pair with its reason, and `boundaries` fails when the first builds the second, directly or through
other crates, by a dependency it always has (not an optional one, a test's, or a build script's).

## Consequences
A new pair that should build side by side is added to `APART` with its reason; the first crate must
not name the second.

## Where
- `tooling/xtask/src/boundaries/apart.rs`: `APART`, `apart_crates_building_each_other`,
  `the_engines_never_build_the_lichess_client`
- `crates/kchess-core-base/src/external_engine.rs`: `ExternalEngineHost`
- `crates/kchess-core-engine/src/engine/bridge.rs`: `FetchLichess`
