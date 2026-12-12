# 0582. The frame benchmark drives the app through its own methods and measures what a person meets

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The frame benchmark (`--features bench`, `KCHESS_BENCH=<scenario>`) drives the real window through
the pages' own methods, with no synthetic input, records GPUI's foreground journal for
`KCHESS_BENCH_SECONDS` after a warm-up, writes a JSON summary to `KCHESS_BENCH_OUT` and quits.
Several of its figures are only meaningful if the run is arranged a certain way:

- A page's first opening also makes the page, and costs much more than opening a page already
  made, which is what most openings are. Measured together, the two mix into one figure.
- The journal is read in batches; a frame drawn before a step but read after it would be counted
  against the page or input of that step.
- An analysis search that finishes stops streaming lines, so the engine scenarios would measure
  an idle board for most of their run.
- The shell redraws whenever its network, account and update observers notify it; in use that is
  up to about ten times a second, and the openings grid has to hold up under it.
- Signing in to Lichess opens its login page in a browser. With the stand-in Lichess (the test
  switches set `lichess_origin`), the app's `answer_host`, not the core, appends the page a
  sign-in opens to `opened-urls.txt` in the profile instead of opening the person's browser. The
  end-to-end tests read the same file (`apps/gpui/src/e2e/mod.rs`, `apps/gpui/src/e2e/screens.rs`).
- `getrusage`'s peak resident memory is in bytes on macOS (kilobytes on Linux).

## Decision
- `pages-tour` opens every page once before measuring, each first opening measured on its own
  (`first_open_ms`); the measured run then opens pages already made (`page_open_ms`).
  `KCHESS_BENCH_TOUR=Openings,Home` tours those pages alone, in that order, so a page's first
  opening is measured without the pages before it.
- Before each step, what the journal holds is added to the totals, so what was drawn before the
  step belongs to the page or input before it.
- The analysis scenarios turn on the infinite search (`ViewPreference::AnalysisInfinite`), so
  lines keep streaming for the whole run.
- `openings-shell` notifies the shell every 100 ms, standing in for its observers.
- `lichess-login` signs in with Connect as a person would: it reads the login page from
  `opened-urls.txt` and, as the browser, returns to the core's callback with its `state` and a
  code. The stand-in signs `BENCH_USERNAME` in with `BENCH_CODE`, the code `return_from_login`
  returns from the login page with; the two must match.
- `LINE_MOVE_EVERY` (1.5 s) makes the scripted line last the benchmark's warm-up and its 30 s run
  (`tooling/xtask/src/bench.rs`). `line_state` runs each side's clock as `full` in
  `crates/kchess-standin/src/lichess/board.rs` sets it (ten minutes, five seconds a move), for that
  side's own moves only. `line_game_next` and `line_tv_next` count the lines `stream` has sent,
  `gameFull` or `featured` first, so the count is the number of plies due; a TV clock loses a
  second a move.
- `max_rss_mib` reads the peak in bytes, so it is macOS only, as is `cpu_time`; elsewhere both
  report nothing.

## Consequences
A change to how pages are made, to the infinite search preference, to the app's record of opened
pages (`answer_host`) or to the login callback's parameters must keep these scenarios working. Removing
the first-opening pass would mix page creation into `page_open_ms` and its budget. Reporting
memory or CPU time on another platform needs that platform's unit.

## Where
- `apps/gpui/src/bench.rs`: `start`, `tour`, `set_up`, `step_every`, `sign_in`,
  `return_from_login`, `Totals`, `cpu_time`, `max_rss_mib`
- `apps/gpui/src/core.rs`: `answer_host`
- `apps/gpui/src/shell.rs`: `notify_shell`
- `crates/kchess-standin/src/lichess/bench.rs`: `LINE_MOVE_EVERY`, `BENCH_CODE`, `line_state`,
  `line_game_next`, `line_tv_next`
