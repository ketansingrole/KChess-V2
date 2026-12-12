# 0661. The core's source scans read every core crate by name, leave out its tests' helpers, and read a split method chain as one

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Some of the core's rules are held by tests that read its own sources for a call it must not make:
a raw spawn outside its scope (`tasks`, ADR 0270), a clock other than the one tests can stop
(`time`), a network that is not its host's or a body read without a limit (`net`). The core is
split into crates, and more may be split off. The crate the core's tests share helpers through
(`kchess-core-testkit`) serves loopback fixtures with `tokio::spawn`, waits on std's clock and
locks by hand, as tests do; only tests link it. rustfmt puts a long method chain's calls one to a
line, so `lock()` and the `.await` that follows it can sit on different lines.

## Decision
- `core_sources` finds the core's crates by name: `kchess-core` and every `kchess-core-*` beside
  `kchess-core-base`, so a crate split off later is read too, but not `kchess-core-testkit`
  (`TESTS_HELPERS`), which is test code like the crates' own `tests` folders.
- Each source is read up to its test module (`before_tests`), without comment lines, and without
  the files a scan names in its `skip` (the module that holds the rule).
- `chains_matching` joins a line that goes on with `.` or `?` to the one before it, so a chain
  rustfmt split is matched as one, and reports it at its first line. `lines_matching` reads lines
  one at a time.

## Consequences
A new core crate must keep the `kchess-core-` prefix to be scanned. Test helpers that break the
core's rules belong in `kchess-core-testkit` or a test module, never in a core crate's sources. A
scan for a call that may follow a chain on a later line must use `chains_matching`.

## Where
- `crates/kchess-core-base/src/source_scan.rs`: `TESTS_HELPERS`, `core_sources`, `before_tests`,
  `lines_matching`, `chains_matching`, `statements`
- `crates/kchess-core-base/src/tasks.rs`
- `crates/kchess-core-base/src/time.rs`
- `crates/kchess-core-base/src/net.rs`
- `crates/kchess-core-base/src/host.rs`
