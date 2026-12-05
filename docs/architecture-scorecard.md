# Architecture scorecard

Where the workspace stands, scored 0–10 for each dimension. The target is 9.5 in every row. Each
score is backed by measured evidence, and the work that moves it is listed under it. Score it
again after each change lands, with the same evidence.

The baseline is from 2026-12-04, `main` at 09d62ba. Two reviews were run independently, one on
the core (`crates/kchess-core*`, contracts, client, service, domain, games, host, delta, the CLI)
and one on the app and tooling (`apps/gpui`, the UI and page crates, `tooling/xtask`, CI). Where
they scored the same dimension, the row gives both.

| Dimension | Core | App and tooling | Target |
| --- | --- | --- | --- |
| Layering and dependency direction | 7 | 8 | 9.5 |
| Modularity and cohesion | 7 | 6 | 9.5 |
| Coupling and API surface | 5.5 | 6.5 | 9.5 |
| Error handling | 6 | 8.5 | 9.5 |
| Concurrency and async | 8.5 | 8.5 | 9.5 |
| Testability and test architecture | 8 | 7 | 9.5 |
| Contracts and wire design | 7.5 | — | 9.5 |
| Build, tooling and CI | — | 9 | 9.5 |
| Consistency and duplication | 7 | 6.5 | 9.5 |

### Projected once #689–#717 land

Scored again against the same evidence, as if every open pull request in Progress were on `main`.
Re-measure each row once they are.

| Dimension | Core | App and tooling | What still holds it below 9.5 |
| --- | --- | --- | --- |
| Layering and dependency direction | 9.5 | 9 | (`ErrorKind` stays in the domain: its puzzle session decides by it, and the domain cannot depend on contracts) |
| Modularity and cohesion | 8.5 | 8.5 | `Core`'s shared fields (kept on purpose, see below) |
| Coupling and API surface | 7.5 | 8.5 | the core crates do not warn of `unreachable_pub` |
| Error handling | 8.5 | 9 | `CoreError` keeps no cause for the log beyond `detail` |
| Concurrency and async | 9 | 9 | three narrow practice and kid-mode races (#715) |
| Testability and test architecture | 9 | 8.5 | Chess.com and voice tests in `kchess-core`; page crates outside the coverage floors |
| Contracts and wire design | 9 | — | |
| Build, tooling and CI | — | 9.5 | |
| Consistency and duplication | 8.5 | 8.5 | |

## What holds it up

- Layers are held by the compiler and by tests. Each core service is its own crate, and so is
  each page. xtask's `boundaries` test (`tooling/xtask/src/boundaries.rs`) refuses calls by
  name, a page crate that names another, and an app crate that builds the core.
- Every `CoreApi` method is one declaration (`crates/kchess-contracts/src/core_api.rs`). The
  wire schema is checked in, and both it and the calls corpus are part of the protocol
  fingerprint.
- Shipped code denies `unwrap` and `expect`, and caps cognitive complexity at 25.
- The GPUI rules are lints over the syntax (`tooling/xtask/src/gpui_lints.rs`).
- Deterministic simulation covers Lichess (`crates/kchess-core/tests/core/simulation/`).
  The scripted core makes the order of answers in the page tests.

## What holds each score down, and the work that raises it

### Layering

- `kchess-core-engine` depends on `kchess-core-lichess`, for the external engine's types and
  the review bridge (`crates/kchess-core-engine/src/engine/bridge.rs`,
  `crates/kchess-core-engine/src/engine/provider.rs`). A Lichess edit therefore rebuilds the
  engines. Fix: move the shared types down and the bridge up into `kchess-core`.
- `ErrorKind`, a wire concept, lives in the domain and is re-exported by
  `crates/kchess-contracts/src/error.rs`.
- `kchess-board` builds the picture recogniser and the PDF renderer, so every page crate waits
  for both. Only the app uses them (`board::picture`, `board::book`). Fixed by #703: they are
  `kchess-ui-reader`, which only the app depends on.

### Modularity

- `Core` has 42 `pub(crate)` fields, reached directly by 18 facade files
  (`crates/kchess-core/src/core.rs`). Measured again, this is narrower than it sounds. Apart from
  the three every area shares (`services`, `database`, `host`), no field is reached from more than
  five files, and the voice fields from two. One struct per area would move code without
  separating anything, so it is not planned.
- The updater's headless code, about 2,250 lines, sits in the app (`apps/gpui/src/updates/`).
  So it is outside the coverage floors and the `unwrap` denial. Fix: a `kchess-updater` crate.
- Long functions: 46 in the core are over 100 lines, and 73 in the app over 150. Fix: split the
  largest, then ratchet `too_many_lines`.

### Coupling and API surface

- The core has 1,651 `pub fn` against 85 `pub(crate) fn`. At least 77 are used nowhere outside
  their crate. Every layer crate re-exports the ones below it.
- The page crates export far more than the app uses: practice has 176 `pub` items, of which the
  app names 23 paths. `unreachable_pub` is not enabled.
- Fix: move the tests of the service crates into those crates, so internals need not be `pub`.
  Then enable `unreachable_pub` crate by crate.

### Error handling

- `Sql::sql` (`crates/kchess-core-store/src/store/sql.rs`) turns every SQLite failure into its
  text. SQLite's error code is lost, and that text reaches the person, against `CoreError`'s own
  rule (plain words).
- Control flow branches on message text:
  - `cause.message == STALLED` (`crates/kchess-core-lichess/src/lichess/watch/`)
  - `contains("no such table")` (`crates/kchess-core-store/src/store/import.rs`)
- `CoreError` has no cause chain for the log.
- The app's `dropped_failure` lint missed answers awaited as tuple fields (`calls.0.await`), and
  so three unlogged failures on the Puzzles stats page.

- The guards over the core's sources (`source_scan::lines_matching`) read only `kchess-core-base`
  and `kchess-core`. Since the store, Lichess, the game databases and the engines became crates of
  their own, about 56,000 lines went unread. Nothing there broke a guard, but nothing would have
  said so.

### Concurrency

- Two process-wide keyed-lock maps are written twice, and a poisoned lock is recovered three
  different ways.
- In the app, 267 tasks are `detach`ed against 54 kept in fields: a superseded load is ignored,
  not cancelled.

### Testability

- About 20,000 lines under `crates/kchess-core/tests/core/` test the service crates' internals
  without naming `Core`. So `kchess-core-lichess` has 74 tests of its own, and an edit there
  rebuilds all of `kchess-core` before its tests run.
- About 11,000 lines of the app's end-to-end tests are for pages that are now crates.
  `kchess-local` has no tests.

### Contracts

- `Frame::Result` (`crates/kchess-client/src/protocol.rs`) carries `value`, `error`, `kind` and
  `aborted` as independent fields, so it can describe an answer that is both or neither. The
  framing is part of the fingerprint only through a constant bumped by hand.
- Some fields were text where the domain has enums: a puzzle session's mode, colour and
  difficulty (#704), and a Lichess game's speed and perf (#709).

### Build and tooling

- `APP_SOURCES` (`tooling/xtask/src/members.rs`) is a list kept by hand beside `ROLES`, but
  `the_app_sources_are_its_ui_crates` fails when a UI or page crate is missing from it. Measured
  again, this holds nothing down.

### Consistency

- Pages keep their own reconnect flag: 16 `reconnect: bool` fields and about 25 hand-written
  `NeedsReconnect` arms. Fix: `Loading` records it.
- Duplicated in the core: the keyed lock, `logged`, bounded body reads, and Retry-After handling.
  `crates/kchess-core/src/ai.rs` also reads an error body with no size limit.

## Progress

The pull requests that act on this scorecard, as they land. Score a row again once its pull
requests are on `main`.

| Pull request | Rows it raises |
| --- | --- |
| #689 The `dropped_failure` lint follows answers awaited from a tuple | Error handling (app) |
| #691 A store failure in plain words, with SQLite's own words kept for the log (`CoreError::detail`) | Error handling (core) |
| #693 A result frame is an answer or a failure, and the frames are part of the fingerprint | Contracts |
| #696 One keyed lock, and one way to reach a poisoned lock | Consistency, Concurrency (core) |
| #697 The source guards read every core crate, and no body is read without a limit | Consistency, Error handling (core) |
| #698 The updater's headless code in a crate of its own | Modularity (app) |
| #699 An earlier database's missing table is asked of its schema, not read from an error's text | Error handling (core) |
| #700 What no other crate names is `pub(crate)`: 92 functions, and the dead code that showed | Coupling and API surface (core) |
| #701 Every app test's disk has room, whatever the disk running it has | Testability (app) |
| #702 A stalled Lichess stream is an answer, not an error told apart by its text | Error handling (core) |
| #703 The picture and book readers leave the board crate for `kchess-ui-reader` | Layering (app) |
| #704 The puzzle trainer's mode, difficulty and colour are enums, not text | Contracts |
| #705 Each crate's tests build with what its test-support code calls, and xtask holds every member to it | Testability, Build and tooling |
| #706 Pages read "needs reconnect" from their `Loading`, not a flag of their own | Consistency (app) |
| #707 The engines reach Lichess through a trait in the base crate, and no longer build its client | Layering (core) |
| #708 Each page crate exports only what other crates use (484 `pub` items to 197), held by `unreachable_pub` | Coupling and API surface (app) |
| #709 Lichess speeds and perfs are typed (`Named<T>` keeps keys KChess does not know), and the game database's copy of `Speed` is gone | Contracts, Consistency (core) |
| #710 The Lichess crate's tests (359, from `kchess-core/tests/core`) run in the Lichess crate | Testability (core) |
| #711 The engine, store and game database tests (142) run in their crates (after #710) | Testability (core) |
| #712 Every headless function is under 100 lines (33 split); clippy `too_many_lines` on every headless root, with a guard | Maintainability (function size) |
| #713 One time-control reader and one speed rule (`kchess_domain::time_control`) replace four parsers and two bound tables; fixes Chess.com UltraBullet misfiling and an overflow | Consistency, Correctness (domain) |
| #714 Page crates unit-test their decision logic (56 → 186 tests; Over the board 0 → 37), extracted from render; two clock bugs fixed | Testability (app) |
| #715 All 286 detached tasks classified; seven stale-answer races fixed (latest answer wins), `Live::write` for edits | Concurrency correctness (app) |
| #716 The app and every Ui/Page crate held to 100 lines a function too (142 split, no exceptions); guard covers every root (after #712, #714, #715) | Maintainability (function size, app) |
| #717 Render only reads everywhere (about 20 render-time writes moved to where the change is learned); the gpui lint follows helpers and mutating calls (after #716) | GPUI correctness (app) |
