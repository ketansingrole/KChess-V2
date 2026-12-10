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
| Layering and dependency direction | 9.5 | 9.5 | 9.5 |
| Modularity and cohesion | 9.5 | 9.5 | 9.5 |
| Coupling and API surface | 9.5 | 9.5 | 9.5 |
| Error handling | 9.5 | 9.5 | 9.5 |
| Concurrency and async | 9.5 | 9.5 | 9.5 |
| Testability and test architecture | 9.5 | 9.5 | 9.5 |
| Contracts and wire design | 9.5 | — | 9.5 |
| Build, tooling and CI | — | 9.5 | 9.5 |
| Consistency and duplication | 9.5 | 9.5 | 9.5 |

Scored again on 2026-12-07 in the afternoon, `main` at 9f9f296, from the sources and CI's
measurements (that morning, at f1331bf, every row was 9.5 but Testability (app), Build and
Consistency (core), at 9).

## What holds it up

- Layers are held by the compiler and by tests. Each core service is its own crate, and so is
  each page. The domain does no I/O and names no service; what one service shows (the sign-in
  page) is that service's, and what one service reads from a site is `kchess-readers`'. Every
  dependency arrow points down: the engines no longer build the Lichess client, no page crate
  names another, and the app reaches the core only through the shared service (or
  `embedded-core` for the benchmark). xtask's `boundaries` test refuses calls by name, a page
  crate that names another, an app crate that builds the core, and test-only items outside a
  test module. The board crate holds the board alone: the databases, players and rating history
  are `kchess-ui-data` (#832).
- Test hooks no longer ship: `Core`'s 14 `*_for_tests` methods and the services' hooks are behind
  each crate's `test-support` feature (#841).
- Every `CoreApi` method is one declaration, and every answer is typed: none returns `Value`.
  A field that takes a closed set of values is an enum, written as the text it always was
  (`Named<T>` where a stored document or an outside server may hold a value KChess does not
  know). What stays text is open: a run's key (drill, lesson, position or flavour), a
  broadcast's points as Lichess writes them, `Hello.kind` (read from other releases). The
  wire schema and the calls corpus are part of the protocol fingerprint, and a frame is an answer
  or a failure.
- Every shipped root denies `unwrap` and `expect`, the app's `main` included, and holds functions
  to 100 lines (`too_many_lines`), xtask included (#845).
- A failure's message is for the person and its `detail` for the log (`CoreError`); no code
  branches on our own error text. A `CoreError` keeps the error behind it in the process
  (`source()`), and its `detail` writes out the whole chain for the log and other processes. The GPUI rules, a failure dropped, an update ignored and an
  answer written back unguarded are lints over the syntax (`tooling/xtask/src/gpui_lints.rs`).
- Each policy times its cooldowns on its own runtime's clock, so a cooldown lasts its time
  whichever runtime runs it (#872, #881); the simulation found the bug, with its seed kept.
- Coverage: the headless crates measure 95.33% of lines against a floor of 95. The UI crates'
  own tests measure 82.28% of lines, 82.03% of regions and 80.88% of functions (58.9% that
  morning), against floors of 82, 82 and 80, and each UI crate against a floor of its own just
  under its measurement. Database, Studies, History, Watch, the explorer, Home, Analysis and
  Practice now draw their pages in their own tests, on the scripted core; those tests found and
  fixed ten bugs a player could meet (a double import, a crash on a broadcast's eval bar, an
  engine left running, ratings dropped, a wrong heading, a Next button with nothing next).
- Every CI job has a time limit, and nothing is retried.

## What holds each score below 9.5, and the work that raises it

Largest gain first in each row.

### Modularity (core 9.5, app 9.5)

- Core: the domain was measured module by module (who names it, what it stands on). The sign-in
  page Lichess and the AI coach show (`records::oauth`) was a service's, not a rule: it is
  `kchess-core-lichess`'s `lichess/oauth/page.rs`, and its four rules-corpus cases are checked
  there. Chess.com's account and game-id naming (`chesscom`) is shared by the core, five pages
  and the app's accounts. What stays is pure,
  does no I/O and has its reason in its module doc: `js.rs` and `misc/` (stored documents'
  values and decoders, the contracts' patterns and unions, used by the store, the core, the
  contracts and the domain's game sessions), and the records, shared by the core, the contracts
  and the pages. The three readers of what a site sends that one service crate alone calls,
  Chess.com's archive games and Lichess's stream events and failed responses, left the domain for
  `kchess-readers`, a pure crate both service crates and `fuzz/` build on: the fuzz build still
  has no network stack, store or keyring, and the readers' 403 rules-corpus cases are checked
  there against the same recorded digests, so nothing holds the core's row below 9.5. The engine's game review is a module of nine
  files (#889).
- App: the command palette, `kchess-ui-app`'s accounts (#905), the Watch and Insights pages,
  the board's input, the Online page's game, the Computer page and xtask's GPUI lints and
  boundaries tests are modules of files with one job each. Measured 2026-12-07 outside tests, no
  module holds over 1,250 lines: the largest are Practice's `guess.rs` (1,247) and Settings'
  `lib.rs` (1,244).

### Testability (core 9.5, app 9.5)

- App: Puzzles' own tests cover 91.36% of its lines (#892, from 56%, the lowest of any page
  then), and its floor follows (55 → 90); Settings is at 87.8% and Over the board at 95.5%.
- The end-to-end suite is 22,776 lines (#919 removed 79 tests the pages' own tests check and
  moved 10 into the pages, every regression kept); what stays runs the real core and the
  stand-in Lichess, crosses pages, restarts the app or lays out several window sizes.
- Core: every real-time sleep in test code was classified (#915): those that waited for
  something now wait for it, and seven copies of one wait loop are one helper. What stays is
  simulated latency and pauses (76), checks that something does not happen (30), bounded
  wait-until loops (35) and a few measured on purpose (backoff, memory).

### Concurrency (app 9.5)

- The chat test's race is fixed (#843); Stress has been green on every run since (12-06
  22:45 and 12-07 06:28, both on `main`).
- A superseded load is cancelled, not only ignored: `Epoch` and `Loading` hold the waits of the
  latest request and drop them on the next, and the pages' reads go through `AppCore::lookup`,
  whose dropped call the service aborts (`Cancel`). 55 of 68 superseded loads moved from
  `.detach()` to a held task (266 → 211 detached in the app's code); the 13 left must run their
  answer even when superseded (a session to stop, a shared cache to fill), and the rest are
  writes, which run to the end.

### Build, tooling and CI (9.5)

- Stress was red every night from 12-03 to 12-06, all on the chat test fixed since (#843); every
  run since is green on macOS, Windows and Linux, the scheduled night of 12-07 included (run
  47815612314).
- A security advisory against a dependency fails `deny` on every pull request the day it is
  published; serde_json's two (RUSTSEC-2026-0649, -0650) were fixed the same morning, with the
  workspace's minimum raised so no lock file can go back (#930).


### Consistency (core 9.5)

- Lichess's answers are read as records (#910, #916: 81 field picks out of a `Value` → 0 outside
  tests), and so are the store's documents and rows (#923: 69 → 17, the rest open shapes passed
  whole); the two crates share one copy of the decode helpers (`kchess_core_base::decode`). The
  reconnect arms are one `done_or_reconnect!` (#902).
- The domain reads its stored libraries, Lichess challenge events, API puzzles, review schedules
  and theme palettes as records too (#929: 160 field picks → 68, of them 53 in
  `misc/documents.rs` and the rest number conversions on typed fields); the decode helpers live
  in `kchess_domain::decode`, re-exported by base. Stored sessions, joined
  tournaments and repertoire misses are read as records too (`SessionDocument::from_stored`), and
  a page's session is typed on the wire and checked by `SessionDocument::checked`: the JavaScript
  value emulator (`J`) they once went through is gone, with the rules corpus pinning the same
  answers for every JSON input.

## Progress

The pull requests that acted on the baseline. Those since (#735–#883: every page a crate, the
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
| #905 `kchess-ui-app`'s accounts a module of eleven files | Modularity (app) |
| #906 The Watch and Insights pages' `lib.rs` split by job | Modularity (app) |
| #907, #913 The sign-in page to the Lichess crate; the three single-service readers to `kchess-readers` | Modularity, Layering (core) |
| #910, #916 Lichess's answers read as records (81 field picks → 0); an opening-popularity overflow fixed | Consistency (core) |
| #915 Tests wait for what they wait on, not a fixed sleep | Testability (core) |
| #919 End-to-end tests: 79 the pages check dropped, 10 moved into the pages | Testability (app) |
| #921 Superseded loads cancelled, in the app and the core | Concurrency (app) |
| #923 The store's documents read as records (69 → 17); one copy of the decode helpers | Consistency (core) |
| #924 The five modules still over 1,250 lines split | Modularity (app) |
| #929 The domain's stored documents, challenge events, puzzles and schedules read as records (160 → 68) | Consistency (core) |
| #892 The Puzzles page tested in its own crate (56% → 91.36% of its lines) | Testability (app) |
| #930 serde_json 1.0.157 for two advisories, its minimum raised | Build (security) |
