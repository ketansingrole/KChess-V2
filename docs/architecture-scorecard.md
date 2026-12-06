# Architecture scorecard

Where the workspace stands, scored 0–10 for each dimension. The target is 9.5 in every row. Each
score is backed by measured evidence, and the work that moves it is listed under it. Score it
again after each change lands, with the same evidence.

The baseline was 2026-12-04, `main` at 09d62ba. Two reviews were run independently, one on
the core (`crates/kchess-core*`, contracts, client, service, domain, games, host, delta, the CLI)
and one on the app and tooling (`apps/gpui`, the UI and page crates, `tooling/xtask`, CI). Where
they scored the same dimension, the row gives both.

| Dimension | Core | App and tooling | Target |
| --- | --- | --- | --- |
| Layering and dependency direction | 9 | 9 | 9.5 |
| Modularity and cohesion | 8.5 | 8.5 | 9.5 |
| Coupling and API surface | 8 | 9.5 | 9.5 |
| Error handling | 9 | 9.5 | 9.5 |
| Concurrency and async | 9 | 8.5 | 9.5 |
| Testability and test architecture | 8.5 | 8 | 9.5 |
| Contracts and wire design | 9 | — | 9.5 |
| Build, tooling and CI | — | 9 | 9.5 |
| Consistency and duplication | 9 | 9 | 9.5 |

Scored again on 2026-12-06, `main` at 332918d, by an independent review that measured every row
afresh from the sources and CI's history (2026-12-04's baseline: 7/8, 7/6, 5.5/6.5, 6/8.5,
8.5/8.5, 8/7, 7.5, 9, 7/6.5). #829 (per-crate UI coverage floors) landed after it, and #832
(`kchess-ui-data`) is open: score Testability and Modularity again once both are on `main`.

## What holds it up

- Layers are held by the compiler and by tests. Each core service is its own crate, and so is
  each page. Every dependency arrow points down: the engines no longer build the Lichess client,
  no page crate names another, and the app reaches the core only through the shared service (or
  `embedded-core` for the benchmark). xtask's `boundaries` test refuses calls by name, a page
  crate that names another, and an app crate that builds the core.
- Every `CoreApi` method is one declaration, and every answer is typed: none returns `Value`. The
  wire schema and the calls corpus are part of the protocol fingerprint, and a frame is an answer
  or a failure.
- Every shipped root denies `unwrap` and `expect`, the app's `main` included, and holds functions
  to 100 lines (`too_many_lines`). Every library root warns of `unreachable_pub` but the
  stand-in Lichess.
- A failure's message is for the person and its `detail` for the log (`CoreError`); no code
  branches on our own error text. The GPUI rules, a failure dropped, an update ignored and an
  answer written back unguarded are lints over the syntax (`tooling/xtask/src/gpui_lints.rs`).
- Coverage: the headless crates measure 95.33% of lines against a floor of 95; the UI crates
  58.85% against 58 (#829), and each UI crate against a floor of its own. Every CI job has a time
  limit, and nothing is retried.
- Deterministic simulation covers Lichess (`crates/kchess-core/tests/core/simulation/`). Page
  tests run on the scripted core, which decides the order of answers.

## What holds each score below 9.5, and the work that raises it

Largest gain first in each row.

### Coupling and API surface (core 8)

- Test hooks ship in the product: 14 `*_for_tests` methods on `Core`
  (`crates/kchess-core/src/core.rs`) and `kchess-core-base`'s `test_host` have no `cfg`, and about
  140 `#[doc(hidden)] pub` items exist only for their crate's own `tests/` (Lichess 54, engines 32,
  core 17, client 11, contracts 9). Fix: a `test-support` feature, as the app's crates have.

### Testability (core 8.5, app 8)

- The app's end-to-end suite is 25,000 lines, much of it for pages that are now crates
  (`apps/gpui/src/e2e/analysis.rs` 2,098, `practice.rs` 2,029, `database.rs` 1,998): an edit to
  one page reruns all of it. Its harness polls a real core in real time (`e2e/mod.rs`), the main
  source of the Stress workflow's failures; testing against a real core is on purpose, but each
  page's own behaviour belongs in its crate, on the scripted core, as the Online page's now is
  (19.8% → 81.3% of its lines, #834).
- Pages with few tests of their own: Books (8), Insights (9), Home (12), Teams (14). The lowest
  coverage after Online: Database 31.6%, History 34.2%, Studies 35.3%, Watch 36.8%.
- The core's tests share support code by about ten `#[path]` includes across crate folders
  (`kchess-core/tests/support/mod.rs` → engines → Lichess `waits.rs`); it belongs in a
  test-support crate beside `kchess-testkit`. About 135 real-time sleeps in test code, mostly
  simulated latency.
- `core_migration::an_import_whose_first_call_is_cancelled_still_seals_the_logins` failed once on
  Windows (12-06). The core asks its host nothing before the first call, so the test's host
  misses nothing; a locked earlier database made the import wait 5 s per table it read. The
  import now stops at the first and the test prints the core's log (pull request pending).

### Concurrency (app 8.5)

- `e2e::live_game::the_chat_counts_what_came_while_it_was_closed` failed on `main` (12-05) and in
  Stress on Windows (12-05, 12-06): find its cause. Stress must be green for several nights.
- 269 detached tasks against 70 kept: each is held by the `unguarded_answer` lint, but a
  superseded load is ignored rather than cancelled.

### Modularity (core 8.5, app 8.5)

- App: `kchess-ui-board` mixes the board with the databases, players, rating history and activity
  (#832 moves them to `kchess-ui-data`). One-module pages: `kchess-page-books/src/lib.rs` (1,923
  lines). Over 1,300: `page-analysis/src/review.rs`, `study_bar.rs`, `apps/gpui/src/palette.rs`.
  xtask is not held to `too_many_lines` (three functions over 100 lines).
- Core: the domain holds what is not a rule (Lichess error records, the OAuth page's look,
  Chess.com parsing, `misc/`, `js.rs`); `engine/review.rs` is 1,425 lines. `Core`'s 36
  `pub(crate)` fields are kept on purpose: apart from `services`, `database` and `host`, none is
  reached from more than five files.

### Layering (core 9, app 9)

- Core: the domain's service records above. `ErrorKind` stays in the domain on purpose: its
  puzzle session decides by it, and the domain cannot depend on contracts.
- App: `kchess-ui-board`'s mixed modules (#832).

### Error handling (core 9)

- `CoreError::detail` is flattened text with no `source()` chain.
- A failed cleanup transaction is dropped unlogged
  (`crates/kchess-core-gamedb/src/gamedb/import.rs`).

### Contracts (9)

- About 15 wire fields are text for an enum: a game's result (four types: `types/gamedb.rs`,
  `types/games.rs`, `watch.rs`, `library.rs`), a position's side and goal, `RunCard.variant`, a
  tablebase category, a tournament's frequency, broadcast points, `judgment`. `Hello.kind` stays
  text on purpose: a service reads hellos from other releases.

### Build, tooling and CI (9)

- Stress has been red every night (12-03 to 12-06), on the chat test above.
- xtask has no function-length lint; `kchess-standin/src/lichess.rs` is 3,393 lines in one file.

### Consistency (core 9, app 9)

- App: 122 ten-line windows duplicated between files, most in four pairs: practice's endgame
  drills and lesson, the repertoire's check and your games, tournaments' create and Swiss, and
  the Computer page's options and Over the board's new game.
- Core: 15 hand-written `NeedsReconnect` arms for writes; about 600 untyped `Value` uses in the
  Lichess, store and domain crates, allowed at their roots (a typed Lichess record layer would
  replace about 200).

## Progress

The pull requests that acted on the baseline. Those since (#735–#834: every page a crate, the
core's services split into crates, typed wire enums, causes kept for the log, `unwrap` denied in
the app, per-crate coverage floors, the Online page's tests) are in `git log`; the re-score above
counts them.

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
