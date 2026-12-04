# Guardrails and verification

Run `cargo xtask check-fast` while editing. It checks format and lints for the workspace and runs
the tests of every package with changes since `main` (committed, staged, unstaged or new) and of
every workspace package that depends on one of them (a vendored crate under `vendor/` tests the
members that build it). A change to `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, Cargo's
configuration (`.cargo/`), `.config/nextest.toml` or the macOS test
runner (`tooling/macos-dev-runner.sh`) runs every test; one to `rustfmt.toml` or `clippy.toml` runs
the format and lints. Tests run under cargo-nextest when it is installed (`.config/nextest.toml`), as in
CI: all test binaries at once, each test in its own process, a hung test killed and named after
five minutes. The app's run under `cargo test`, since each of its tests starts GPUI. This is an editing aid; related tests do
not establish complete regression coverage.

CI's runners have 3 or 4 slow cores, and most tests that went red only there passed on a fast Mac
first: an answer or event that came in an order the code did not expect, a wait that ran out, work
that grew with the core count. `cargo xtask check-fast --slow` runs the tests as a runner would:
built at full speed, then run on a share of the machine (`taskpolicy -c utility` on macOS,
`taskset` to two cores on Linux), with `KCHESS_CORES=2`, which KChess's own counts of cores go
through (`kchess_host::env::cores`; clippy refuses `available_parallelism`), `TOKIO_WORKER_THREADS=2`
for Tokio's runtimes (GPUI's executor still starts a thread per core), and `KCHESS_TEST_JITTER=20`,
which delays each of the app's core answers and events by a seeded random time up to 20 ms, events
in their order (`crates/kchess-ui-app/src/jitter.rs`). Then it runs the tests whose lines changed
since `main` 10 times over (`--repeat <n>`), since a race shows in one run of many: a line in
a test, its attributes or doc comment, not in a helper it calls. Run it on a
change that touches timing, ordering or threads, and on a test CI found flaky. A test that fails
there prints its `SEED`; `SEED=<n> KCHESS_TEST_JITTER=20` gives it the same delays again. It
cannot show what only Windows or Linux does.

The core measures every deadline, timeout and wait on Tokio's clock (`tokio::time::Instant`,
`sleep`, `timeout`), never `std::time::Instant`, and a test of the core's sources refuses the latter
(`time::tests`). A core test of a retry, a backoff or a cooldown stops that clock
(`#[tokio::test(start_paused = true)]`): the wait passes at once and the same way every run, where a
real one costs its length and passes or fails with the machine's load
(`lichess::policy`'s `a_cooldown_lets_a_request_through_when_it_ends` waits out a minute). It
holds only for work that waits on nothing but the clock: a test that talks to a loopback server
runs on the real clock, since a paused one moves on while the socket is waited for.

The core sends every request through `net::Http`, built with its host's transport
(`Host::transport`; `net.rs`'s test refuses a reqwest client anywhere else in the core). With none
it is the network; a test's host can answer in memory instead, on Tokio's clock, with deadlines and
a stream's silence limit applied as on the network. So a whole flow runs against a service in
memory on the paused clock, every run of a seed the same run, in milliseconds. `tests/core/simulation/`
plays Lichess that way (`tests/support/lichess_sim.rs`): a seed picks the latencies, split
lines, dropped and silent streams, lost, failed and throttled requests, and what Bob and Alice's
phone do, and a player acts on what the core reports. `live` plays a real-time game with double
clicks, retries and absences: no move went more often than it was tried, help stayed locked while
the game was on and the board came to show Lichess's game. `correspondence` replies from
notifications that go stale while the phone plays, in a game that comes back to the same
position: each reply landed on the turn it was confirmed for, once. `challenges` sends, abandons
and withdraws challenges and answers Bob's: one given up on is withdrawn on Lichess, an answer
goes once, a settled challenge leaves the inbox and an accepted game reaches the board; by
correspondence, both ways, Alice's challenge waits on Lichess until Bob answers or she withdraws it,
and each accepted game is opened from her games and played out.
`tournaments` joins an arena, a team battle (with one of Alice's teams in it, its teams' standings
read once it ends, as a Swiss event's are), an arena for a team's members (its verdict says she may join only when Lichess
would take her) or a Swiss event (joining its team first when Lichess turns her away), pauses in
it and comes back: every game it pairs
reaches the board by itself and is played out, even when its start arrives before the last game's
end, and the finished event is forgotten once looked up; in an arena, help is never lent from a
join that succeeded until a pause that did, nor after the arena ends.
`bulk` schedules a bulk pairing between Alice and Bob, both connected, and sometimes cancels it:
Lichess holds only the pairing meant, even when scheduling's answer was lost, a cancel that
succeeded makes no game, and every game it makes reaches the board and is played out.
`teams` has Bob join an open team and ask to join Alice's, which she answers, and Alice message her
team: each answer and message is given once, what KChess says of it is what Lichess holds, and every
team page reads back as Lichess has it.
`chat` plays a real-time, correspondence, Swiss, arena, simul or bot game whose players and
spectators talk, Alice too, as the app's online game shows it, with lila's chat rules (no players'
chat on the web in an event's game, the spectators' room streamed only to bots, an empty one
"not found"): the panel shows no spectators' line until the game is over, then ends with both
rooms exactly as Lichess keeps them (150 lines each), through dropped streams and failed reads, a
correspondence game's earlier chat, its phone's lines and a gallery talking far past that
included, and never loses the players' lines on the way; no line reaches Lichess twice, and a
"Good game" after the end reaches it.
`simuls` lists a simul while it takes players and runs, and watches its host's boards through
dropped, failed and silent streams: each watch shows only its game's positions, in order, keeps
up with it and ends on its last one.
`tv` watches a TV channel featuring one game after another, each with a gallery talking, as the
Watch page shows its chat: the chat shown is always the shown game's, what Lichess keeps of it no
older than when it was asked for, and it is asked for again every 15 seconds though no move
comes, through long thinks and dropped feeds.
`SEED=<n>` replays a run exactly, `SIM_TRACE=1` prints each run. The core's blocking work (its
credential store, its files) runs on real threads, so two requests can reach the simulated
Lichess at one instant in either order: each request, and each thing Lichess does by itself,
draws from a generator of its own, made from the seed and what it is, never from a shared one.
A change to online play, streams or the request policy adds the fault or the step it is about
there.

A store or other state that many commands change is tested against a model of it: random
commands (`kchess_testkit::random`, whose failures name their `SEED`), each applied to the real
thing and to a plain list that says what it should hold, and the two compared after every one,
refused commands included. `store::studies`'s `random_commands_leave_the_library_its_model_expects`
is the pattern.

A page's own behaviour (what it shows while a read is out, which answer wins when two race, how
it reads a failure) is tested in its crate over a scripted core (`kchess_ui_board::testing::Started::
scripted`, `docs/app-crates.md`): the test makes the order of answers and events, so a race a
loaded runner hits now and then fails on every run, here first.

The app's end-to-end tests (`apps/gpui/src/e2e`) run the whole app headless over a fresh profile
with the scripted engine: `cargo test -p kchess-gpui e2e::`, or one area with `e2e::computer`.
They run with the app's unit tests in `cargo xtask check`, and in CI's `gpui` job on macOS,
Windows and Linux (CI's `check` job runs `check --without-app-tests` beside it).

`e2e::audit` opens every page at the minimum, a mid and the default window size and fails when a
control has no accessible name, runs past the window's side or overlaps another control, or when
more controls fall under 24 px than its ratchet allows (lower it as they grow). For UI changes,
compare pictures of every page before and after: on macOS,
`KCHESS_SCREENSHOTS=<dir> cargo test -p kchess-gpui e2e::screens -- --ignored` renders them
offscreen into `<dir>/<width>x<height>/<page>.png`.

Frame cost has two guards ([docs/benchmarks/frame-guards.md](docs/benchmarks/frame-guards.md)).
Every end-to-end test fails when a frame it draws waits outside the main thread: a call to the
system, the core, the clipboard or the disk says so with `slow_calls::call`, and the tests draw
every frame inside `slow_calls::drawing`; mark a new such call the same way. Any other frame cost
needs `cargo xtask bench` on a Mac; `--fail-above 2` fails when the first build's frames cost
over twice the last's. A GitHub macOS runner draws no frames, so CI cannot run it.

`cargo xtask install-hooks` points Git at `.githooks`. Its pre-push hook runs the full
`cargo xtask check` when a push updates `main`, and refuses if the pushed commit is not HEAD or
the working tree has uncommitted or untracked files, since `check` would test those instead. A
push of another branch runs nothing. Skip it only on purpose: `KCHESS_SKIP_PRE_PUSH=1 git push …`.

Code reaches `main` through a pull request, whose CI (below) tests it before it lands; run
`check-fast` before opening it. GitHub's rulesets
refuse direct pushes to `main`: a pull request merges once CI's `ci-passed` check is green. The
check is `cargo fmt --check`, clippy over every target and over the app as it ships (its UI crates without the tests' features) with
warnings denied (and `unwrap`/`expect` denied in libraries and shipped binaries), the notices
check, the workspace hack (`crates/kchess-hack`: one feature set for every dependency, whichever
packages a command selects; after a dependency change run `cargo xtask hack`, with
`cargo install cargo-hakari`, which Dependabot's crate updates get from CI), the release metadata, and every test, under the coverage gate when `cargo-llvm-cov` is
installed. Packaging changes also need `cargo xtask package` on the platform they touch. CI runs
`check` and `cargo deny` on Linux, the app's tests on macOS, Windows and Linux, and every other
member's lints and tests on macOS and Windows (`.github/actions/headless-tests`). It also packages for macOS
and Linux, builds the Snap and runs the Windows upgrade workflow, which packages for Windows, on a
pull request that may change packaging, on a release commit, and nightly when packaging may have
changed since `main` last packaged successfully; a push to `main` otherwise does not, since its
pull request packaged. The Snap is the exception: never on a pull request, since its build depends
on the Snap Store, whose outages held pull requests. Run `CI` by hand (`gh workflow run ci.yml`) to
package `main` now, or with `--ref <branch>` to build a branch's Snap before it merges.
Only a release commit's packages off a pull request use the release profile's LTO, fat on Linux and
Windows and thin on macOS (`docs/benchmarks/2026-11-30-thin-lto.md`); the others, its version pull
request's included, link without it.
A change to documents alone (`docs/` and the top-level guides) runs none of it. `cargo xtask release-verify` refuses a commit
whose CI did not run and pass every job, and every push to `main` runs CI to the end.

## Ownership

- The core (`crates/kchess-core`) never depends on a frontend; how frontends reach it is in
  `CORE_FRONTENDS.md`.
- Every core method is declared once in `core_api!` (`crates/kchess-contracts/src/core_api.rs`),
  naming a check for every argument, including optional ones; a call with too few or too many
  arguments is refused before any check runs. Domain and service validation still runs after. The
  core implements the trait the declaration makes, so a method it does not answer fails to
  compile; `tests/core/facade_dispatch.rs` checks it answers no other name.
- The Rust puzzle service is the only owner of `puzzles.db`; the core's store
  (`crates/kchess-core-store/src/store`) is the only owner of `kchess.db`.
- The facade (`crates/kchess-core/src/facade.rs` and `facade/`) answers every method once the
  dispatch has checked its arguments and, for a method declared with `#[assist(..)]`, refused
  engine help during a live game. Close aborts in-flight work (an engine search, a Lichess
  request, a puzzle download) and waits for the facade calls it started; later calls fail with
  `The KChess core is closed.`. One live core holds a profile, released on close
  (`profile_lock.rs`).
- The dispatch runs each method as a boxed future (`kchess-contracts/src/api.rs`): the method
  table inlined as one future overflowed a worker stack.
- Add a crate only with a reason in the commit message; its license must be GPL-compatible
  (`deny.toml`).

## Logging: never swallow errors

- Every error is either returned or logged with context through the core's host
  (`Host::log`, `Level::Debug/Info/Warn/Error`, with a scope such as `engine` or `lichess`):
  debug for expected or benign outcomes (cancel teardown, cache miss), warn for recoverable ones
  (cache write, reconnect, throttle), error for failures needing attention.
- In the app's crates a failure nobody returns goes through `kchess_ui_app::log::ResultExt`:
  `.log_err()` (error) or `.warn_on_err()` (warning) logs it with the file and line that dropped
  it, and `.ok_if_missing()` first when removing what may already be gone. `let _ =` is left for
  what cannot fail in a way worth knowing: a closed view's `update`, a send to a receiver that
  has gone.
- Never log tokens, passwords, request bodies or PGNs; the diagnostics export redacts Bearer
  tokens, `lip_`/`lio_` keys, OAuth codes and emails. Cancellations log at debug.
- Expected cancellations stay distinguishable from failures (a cancelled search is an
  `AbortError`). A panic in a core task is caught and logged (`kchess-core-base/src/panics.rs`,
  `tasks.rs`).

## Lifecycle ownership

The core's background work belongs to its scope: spawn it with `kchess_core::tasks::spawn`,
never `tokio::spawn` (`tasks::tests::the_core_spawns_only_in_its_scope` refuses one). A task
spawned while a call runs, or from such a task, is the core's, and `Core::close` stops and waits
for all of it before the database and the profile are let go.

Replaceable work carries an epoch or generation, checked after every await before its answer is
adopted (the app's pages do this for every lookup, read and search). What a page shows from the
profile is a live read instead: the method names the areas it reads (`#[reads(..)]` in
`core_api!`) and the page keeps its answer in `kchess_ui_app::live::Live`, which reads again on every
change to them, shows only the latest answer and reads again after a change made meanwhile. Use `EngineContext::lease`
(`crates/kchess-core-engine/src/engine/mod.rs`) for engine configuration and search; it releases the
scheduler on success, failure and cancellation. `UciController` (`engine/uci.rs`) owns process
deadlines and UCI pipes.

For each escaped regression, preserve the reproducer and test its sequence: late replies,
overlapping requests, cancellation, lost credentials, interrupted writes and recovery. When a
generated or fuzzed case finds a defect, keep its seed and a focused reproducer.

Timing races in the app's tests show up under load: `cargo test -p kchess-gpui -- --test-threads=40`
runs the suite oversubscribed and should pass as reliably as a plain run (`cargo nextest run -p
kchess-gpui --test-threads=40 --stress-count 3` repeats it, each test in its own process). The nightly Stress workflow runs it on Windows, macOS and Linux. The harness runs with
reduced motion, so dialogs and popovers are at rest when a test clicks them.

## Coverage and corpora

- `cargo xtask check` runs `cargo llvm-cov` over the workspace (without the app's views and the
  tooling, whose own tests still run) and fails below the floors in `tooling/xtask/src/check.rs`,
  which are rounded down from the measured totals and dated there. Its summary is kept in
  `test-results/rust-coverage/summary.json` and uploaded with CI's measurements. Ratchet the
  floors up when the totals rise; lower them only with a measurement that explains the drop.
- `crates/kchess-domain/tests/rules_corpus.rs` replays 32k rules calls recorded from the former
  TypeScript suites; regenerate it only for an intended behaviour change.
- `fuzz/` holds cargo-fuzz targets for PGN, FEN, UCI output, online events and the game tree,
  over the typed rules; `check` builds them when the rules change, and
  `.github/workflows/fuzz.yml` runs them.
- Every third-party address the core reaches is in `crates/kchess-core-base/src/sources.rs`, with who
  runs it; xtask's `every_third_party_address_is_a_source` refuses one anywhere else. Each
  download there has a check in `cargo xtask source-check`, which asks for a small part of it (an
  archive's index, a release listing, a file's first bytes) and fails naming the source and its
  owner; the weekly Sources workflow (`.github/workflows/sources.yml`) runs it.
