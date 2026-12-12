# 0489. A frontend's shipped code names no core crate and makes no HTTP request, and a source check holds it there

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The app and the CLI talk to the core by `CoreApi` method name (`core_api!`), and read its errors
and log levels from `kchess-contracts`. The command line can embed a core through
`kchess-service`, and so can the app's tests and benchmark (`embedded-core`), so the compiler alone
cannot keep the rest of their code from reaching into the core.

The app builds `kchess-service` only in its tests and with `embedded-core`, which clippy's
workspace run turns on through `bench` ([0096](0096-xtask-clippy-runs.md)). A use of
`kchess_service` outside the file that starts the core therefore compiles in every run a developer
sees, and breaks only the app as it ships (found 2026-12-03).

The core owns networking. The updater is the one exception: the app replaces itself, which a core
it may be sharing with other windows cannot do for it.

Until 2026-12-03 the app, finding no service beside it, ran a core of its own and linked the
whole core to do so; leaving it out took the macOS release app from 87.6 MB to 69.4 MB
(`docs/shared-core.md`, "Size").

`kchess-client` holds the profile's core as a frontend holds it without depending on the core
(`docs/shared-core.md`, "Clients"): the crates a frontend is built from depend on it, so a change
to the core rebuilds only the programs that host it (the app, the command line, the service).

The source check alone does not keep a UI crate from building the core through its dependencies. On
2026-11-20 ten UI crates built the core's crates through `kchess-ui-app` naming `kchess-service`,
so their builds and tests ran again for 91 of the core's 221 commits that month, none of which
touched a frontend. An app that linked the core beside the `kchess-service` it runs shipped the
core twice: on 2026-12-03, 75,141 of the debug app's 220,542 symbols were the core's, all of them
also in the service, and the app relinked after every edit to the core.

## Decision
`tooling/xtask/src/boundaries.rs` reads the shipped code of the frontends (`FRONTENDS`: the app's
sources, the updater's and the CLI's) and refuses, line by line, each `RULES` needle outside the
files allowed to name it:
- `kchess_core`: no frontend names it. The app starts its core through `kchess-client` (and, for
  its tests and benchmark, `kchess_service::embed`); the command line through `kchess-service`.
- `kchess_service`: only the files that start the core. In the app that is its core in its own
  process, behind `embedded-core`; in the command line, the files that serve or embed the core.
- `reqwest`: only the updater's download of the update feed and installers. No login is sent.

Tests may name anything: the app's `e2e`, `tests/` folders, `tests.rs` files (`is_test_file`) and
the inline test module, which `shipped` cuts off. `shipped` finds that module by its marker and
relies on it coming last in the file, which `every_test_module_comes_after_the_code` holds; it
accepts the marker with CRLF line ends, as a Windows checkout has them.

A build without `embedded-core` (and not a test) embeds no core: its `embed` refuses, and `mode`
turns a layout that asks for a core in this process into "the core service is missing", rather
than run a core the command line and other windows cannot share. When a service is beside it and
a development run asked for one (`KCHESS_CORE_MODE=embedded`), it says instead that this build has
none (`NOT_EMBEDDED`).

`tooling/xtask/src/boundaries/core_crates.rs` reads `cargo metadata` and refuses any UI crate, page
or the app (`crate::members::role`) that reaches a core crate (`CORE_CRATES`: the `kchess-core-*`
crates, `kchess-core` and `kchess-service`) through the workspace members it always depends on: an
optional dependency, a dev-dependency or a build dependency does not count, so tests may build a
real core (the `real-core` feature) and `test-support`'s scripted core builds none. Each offender
is reported as the path it takes.

## Consequences
A new file that must start the core or make its own requests is added to its rule's allowed list,
with the reason here. A new frontend crate is added to `FRONTENDS`, or the check does not read it.
`is_test_file` and `shipped` are shared by the other boundary checks (`look`, `dates`, `messages`,
`typed_calls`), so a change to what counts as test code changes all of them.

## Where
- `tooling/xtask/src/boundaries.rs`: `Rule`, `FRONTENDS`, `RULES`, `is_test_file`, `shipped`,
  `offences`, `check_in`, `the_app_names_the_service_only_where_it_starts_the_core`
- `tooling/xtask/src/boundaries/tests_last.rs`: `every_test_module_comes_after_the_code`
- `apps/gpui/src/core.rs`: `embed`, `EMBEDS`, `mode`, `NOT_EMBEDDED`, `no_service`,
  `a_build_that_embeds_no_core_says_the_service_is_missing`
- `apps/cli/src/core.rs`
- `crates/kchess-updater/src/download.rs`
- `crates/kchess-client/src/lib.rs`: crate root
- `tooling/xtask/src/boundaries/core_crates.rs`: `CORE_CRATES`, `ui_crates_building_the_core`,
  test `the_crates_the_app_is_built_from_never_build_the_core`
