# What each platform can measure

Every frame figure in these notes came from one Apple M5. This page says what the other
platforms, and CI's runners in particular, can and cannot measure, and where each figure is kept.

## Three kinds of figure

| Figure | Where it comes from | Needs |
| --- | --- | --- |
| Real frames: draw time, frames a second, input to frame, launch to a drawn window | `cargo xtask bench` over a `--features bench` release build (`apps/gpui/src/bench.rs`) | A display that draws: a real Mac, Windows or Linux desktop |
| The main thread's work: reads, views, layout, a move and the frame's layout | The headless end-to-end benchmarks (`apps/gpui/src/e2e/perf.rs`) | Nothing: GPUI's test platform, any machine |
| A frame that waits outside the main thread | `slow_calls` in every end-to-end test (`frame-guards.md`) | Nothing: it is a counter |

## CI's runners

GitHub's `macos-latest`, `windows-latest` and `ubuntu-latest` runners have no GPU and no display
that draws: the frame benchmark's window drew 0 frames a second there (`frame-guards.md`, "Why not
nightly in CI"). So:

- **Real frames: not on CI.** `cargo xtask bench` needs a machine whose window draws. Run it by
  hand on a Mac, a Windows PC or a Linux desktop. `--budgets` checks one build against launch and
  input budgets (`docs/adr/0083-launch-window-before-the-core.md`); `--fail-above` compares two.
- **The main thread's work: on every runner, every pull request.**
  `e2e::perf::launch_and_a_move_on_this_platform` runs from the test build the app's tests already
  made (seconds, no second build). It times the launch window's first frame without the core, the
  launch to a ready Workspace with the embedded core, and twelve moves on the board, each to the
  end of its frame's layout. CI keeps its JSON as the `perf-<os>` artifact. It is a debug build on
  a shared runner, so its figures show how the platforms compare and how a change moves them, not
  what a player's machine does; it gates nothing.
- **The launch budget's floor: on every runner.** `e2e::launch::the_window_is_drawn_before_the_core_has_started`
  fails if the skeleton window takes over 1 s to draw headless, and if it waits for the core at all.

## Low-end hardware

No figure here comes from a low-end machine. The headless figures from the Windows and Linux
runners (3 or 4 shared cores) are the closest stand-in. A run of `cargo xtask bench --budgets` on
a low-end Windows laptop and on a Linux desktop without a discrete GPU would close the gap; until
then the budgets are set from the M5's figures with room to spare, and the scorecard says so.

## Every launch logs its own times

Each launch writes "Launch: window drawn after … ms, ready after … ms" to the profile's log at
Info, on every platform, so a player's diagnostics report (Settings → Data → Export diagnostics)
carries the figures from their own machine.
