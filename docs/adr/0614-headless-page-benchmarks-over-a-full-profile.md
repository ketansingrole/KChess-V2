# 0614. The headless page benchmarks run over a profile filled to the library's limits

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Starting the app and opening a page cost what the profile holds: the app reads the played games
and studies to start, and pages read them to resume. A benchmark over an empty profile hides
those reads. GPUI's test platform draws no pixels, so a headless run times only the main
thread's work (reads, views, layout), not the GPU's. Slow openings were found by profiling the
benchmark (`perf record -g`, `docs/benchmarks/2026-11-08-library-reads.md`), which needs each
timed step to show up as its own frame in the samples. The app also makes some pages a moment
after its window shows (`shell::prewarm`), so a page's first opening depends on that having
happened.

## Decision
- `start_and_open_every_page_over_a_full_profile` fills the profile to `MAX_ARCHIVED_GAMES`
  played games and `MAX_STUDIES` studies, restarts the app over it five times, and prints the
  medians of the start's phases, each page's first and second opening, and six 300 px wheel
  steps per page. The wheel is aimed at 60% of the window's width, past the sidebar at its left.
- Before the openings it makes the pages the app makes ahead, as `shell::prewarm` does, and
  reports the resident memory that grew (Linux only, from `/proc`).
  `KCHESS_PERF_PREWARM=all` makes every page ahead instead, to see what that would buy;
  `KCHESS_PERF_PAGES=Studies,Game history` opens only the pages with those labels, to profile
  them.
- `redraws_of_a_reviewed_game_and_a_studies_search` times the frames whose work is kept between
  draws: the Analysis board redrawn over a reviewed 80-ply game, as each engine line redraws it,
  and keystrokes in the Studies search over `MAX_STUDIES` studies.
- The timed steps (`opening`, `scrolling`, `redrawing`, `keystroke`, `moving`) are
  `#[inline(never)]`, so a profile can pick out their samples.
- These benchmarks are `#[ignore]`d and not part of `check`; they print figures and gate
  nothing (`launch_and_a_move_on_this_platform`'s budgets are in
  `docs/adr/0216-performance-budgets-and-the-real-window.md`). Run them with
  `cargo test --release -p kchess-gpui e2e::perf -- --ignored --nocapture`.

## Consequences
Raising a library limit raises what the benchmark fills, through the domain's constants. A
change to how pages are made ahead must keep the benchmark making them as the app does, or the
first openings it reports stop being the ones a player sees. Inlining a timed step loses it in
profiles. Nothing here measures the GPU's work.

## Where
- `apps/gpui/src/e2e/perf.rs`: `fill_to_the_library_limits`,
  `start_and_open_every_page_over_a_full_profile`, `redraws_of_a_reviewed_game_and_a_studies_search`,
  `opening`, `scrolling`, `redrawing`, `keystroke`, `resident_mib`
- `apps/gpui/src/shell.rs`: `prewarm`, `prepare`
- `crates/kchess-domain/src/library.rs`: `MAX_ARCHIVED_GAMES`, `MAX_STUDIES`
