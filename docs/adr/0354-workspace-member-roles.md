# 0354. Each workspace member's role is named in one table, and a member it does not name is a headless library

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`check`, `licenses`, `hack`, `package`, `dependencies` and `boundaries` each need to know whether a
member ships, is the app, is UI, or is tooling. Asked separately, they drift. Most members are
headless libraries of the core, shipped only through the programs that depend on them and tested
under the coverage gate.

The roles differ in what checks them:
- The GPUI app (`kchess-gpui`) ships; its views are checked by its end-to-end suite rather than by
  coverage, and its tests run under `cargo test` as one binary whose tests each start GPUI.
- The crates every page builds on (`kchess-ui`, `kchess-ui-*`) and the pages (`kchess-page-*`,
  named by no other page) ship inside the app; their views are checked by the app's end-to-end
  suite rather than by coverage, and their own tests run with the headless members'.
- The programs (`kchess-service`, `kchess-cli`, `kchess-voice`) ship beside the app in every
  package: they are built for release, attributed (`licenses`) and checked for `unwrap` (`check`).
- A library only the app depends on (the tray, the PDF reader, the diagram reader, the updater) ships
  inside the app and is tested under the coverage gate like a headless one, but is not headless, so
  the workspace hack leaves its dependencies out: the hack never makes a headless member build the
  app's or xtask's dependencies.
- Tooling (`xtask`, and the stand-in Lichess `kchess-standin` it shares with the app's tests) is
  checked by running it.
- Test support (`kchess-core-testkit`) is only ever a dev-dependency (`dependencies`), so nothing
  shipped builds it; it is checked by the tests that use it, takes the prefix of the layer whose
  tests it serves, and fails the calling test with `expect`, as test code does.
- The workspace hack (`crates/kchess-hack`) is depended on by every member only so dependencies
  build with one feature set; nothing ships its own dependencies.

The updater is its own crate, apart from the app, so it is held to the libraries' rules (no
`unwrap` outside tests, the coverage floors) and its tests run without GPUI.

## Decision
`tooling/xtask/src/members.rs` holds the one table (`ROLES`) of `Role`s. A member it does not name
defaults to `Role::Library`. `shipped`, `uncovered`, `ui`, `test_support` and `headless` are read
from it. Because a crate only the app uses would wrongly default to a headless library, `hack`
refuses a headless member no shipped program depends on (`unreached`): such a crate belongs in the
table.

## Consequences
A new app-side, UI, page, program, tooling or test-support crate is added to `ROLES`, or `hack`
refuses it. The table is held to the workspace (`the_table_names_workspace_members`), so a renamed
member cannot silently fall back to a library, and each member's name is held to its role's layer
(`every_members_name_says_its_layer`, ARCHITECTURE.md's "Crate names").

Test support is only ever a dev-dependency, so a program cannot come to rely on a test's helper.

Each core crate turns on only the parts of `kchess-core-testkit` its tests use (its features
`store`, `lichess`, `engine`; the wire recordings' check, the tests' host and waits always), so no
crate's tests build a service over it. A crate's integration tests (its `tests/` folder) link the
crate under test as the same ordinary library `kchess-core-testkit` builds on, so a type the
testkit hands out (`kchess_core_store::store::Database`) is the type those tests name; a unit test
inside the crate under test would see a second copy of that type.

## Where
- `tooling/xtask/src/members.rs`: `Role`, `ROLES`, `role`, `shipped`, `uncovered`, `headless`
- `tooling/xtask/src/hack.rs`: `unreached`, `headless_packages_build_nothing_more`
- `tooling/xtask/src/dependencies.rs`: `test_support_built`,
  `the_tests_helpers_are_only_dev_dependencies`
- `tooling/xtask/src/check.rs`: `unwrap_free_roots`
- `crates/kchess-updater/src/lib.rs`: crate root
- `crates/kchess-core-testkit/src/lib.rs`: crate root, crate attributes
- `crates/kchess-core-testkit/Cargo.toml`: `[features]`
