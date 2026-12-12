# 0147. The build sweep deletes a compiled unit only when Cargo's own records say no current build may use it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Cargo names every unit it compiles by its package and a hash. The hash covers the package's
version, its features, its dependencies' hashes, the profile and the compiler, and Cargo never
deletes a unit: its folder (`build/<package>/<hash>`, holding `fingerprint` and `out`, since Cargo
1.100; before, `.fingerprint/<package>-<hash>`, `deps/…-<hash>…` and `build/<package>-<hash>`,
which 1.100 leaves where they are) and rustc's incremental cache for it
(`incremental/<crate>-<id>`, up to 1 GB each) stay after a release bump, a lockfile change or a
new compiler has given the unit a new hash. By 2026-11-10 the main checkout's `target/debug` held
104 incremental caches of `kchess_service` and 74 of `kchess_core`: 76 GB of incremental caches,
31 GB of `deps`.

Age alone says nothing about whether a unit is needed again: Cargo stamps a unit
(`invoked.timestamp` in its fingerprint folder) when it compiles it, not when a build finds it
fresh and uses it.

## Decision
A unit is current when Cargo's own records say a build may still use it:

- It is the newest build of its identity (package, target, check or build, own features, flags,
  config and compile kind) among the units built on their own (nothing depends on them, or they
  were built after everything that does). Its older builds are replaced. Builds of one identity
  stamped at the same moment are all kept.
- Unless its package no longer has its target (a test, binary, example or bench deleted or
  renamed: `cargo metadata --no-deps` of the workspace does not list it; a library or build
  script lasts as long as its package, and a package Cargo does not list keeps every target), or
  the same target was built with other features or flags more than `LEFT_BEHIND` (a week) after
  it and this variant not since. Nothing will build either again under the same identity, so
  nothing would replace them: on 2026-11-11 the main checkout kept 86 builds of deleted tests
  that way. A week of building the other variant means a variant used once a week is kept.
- Or a current unit depends on it, by the fingerprint each fingerprint records for its
  dependencies. A dependency rebuilt in place since has a new fingerprint that names no unit; then
  the units it may be (its package's build script runs for `build_script_build`, otherwise each
  library of that crate name) built since the dependent was are kept. Keeping every unit of the
  name instead kept all 51 builds of `kchess_core`.

Every other unit goes: its fingerprint, outputs and incremental cache. A unit whose fingerprint
cannot be read (`unit` answers `None`) keeps its whole folder.

Check and build of the same target are told apart by their outputs: anything beyond `.d`,
`.rmeta` and `.o` files is a build, `.rmeta` alone a check. Examples are built into their own
`examples` folder, so the old layout reads outputs from `deps` and `examples`: without an
example's outputs its check and build would look the same, and the newer would replace the other.
In the 1.100 layout, a build script's run has `run` beside `fingerprint`, and its `out` is the
script's own `OUT_DIR`, not Cargo's outputs, so it counts as having none.

An incremental cache belongs to the unit whose compilation started it: Cargo stamps the unit just
before it starts rustc, and rustc names each session folder (`s-<start>-<random>[-<id>]`, and its
`.lock` file) after its start time in microseconds, in base 36. A cache is deleted only when every
unit of its crate stamped at most a minute (`STAMP_BEFORE_SESSION_AT_MOST`) before its newest
session's start, allowing a second of `CLOCK_SKEW` since the two clocks are read separately, is not
current, and there is at least one; a cache it cannot place is kept.

The sweep runs under Cargo's build lock, before `check`, `check-fast` and `app`, ahead of the
object sweep.

## Consequences
What this gets wrong costs a build, never a wrong one: a variant built less often than every
`LEFT_BEHIND` while another is built, or a target that exists only on another branch, is compiled
again from scratch when next used. On 2026-11-10 `cargo xtask sweep --dry-run` found 922 replaced
builds, 63.6 GB, in the main checkout's 105 GB `target/`; on a copy of a smaller one, deleting them
kept `cargo build -p kchess-gpui` and `cargo test --workspace` fresh (nothing compiled). A change to
the rules must keep unreadable units and unplaceable caches, and keep every dependency a current
unit may use.

## Where
- `tooling/xtask/src/superseded.rs`: `current`, `unit`, `droppable`, `removed`, `LEFT_BEHIND`, `session_start`, `cache_superseded`, `flat`, `nested`, `plan`
- `tooling/xtask/src/sweep.rs`: `superseded`
- `tooling/xtask/tests/commands.rs`: `replaced_build` (the `.fingerprint`/`deps` layout),
  `replaced_nested_build` (the Cargo 1.100 layout: each build under `build/<package>/<hash>` beside
  its `fingerprint`, the profile folder known by Cargo's lock)
