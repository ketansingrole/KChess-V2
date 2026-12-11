# 0447. A progress bar's fill glides to each new share at an even pace

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core reports a download's or an import's progress at most four times a second
(`PROGRESS_REPORT_GAP`, `REPORT_EVERY`, 250 ms apart). A fill that jumped to each new share moved
in steps. GPUI's `with_animation` starts its animation again whenever its target changes, so a new
share arriving mid-way would restart the fill's motion from its old start. GPUI keeps an element's
state between frames only for an element with an id: it hands such an element its global id, and
an element without one gets none.

## Decision
- `progress_bar` draws its fill through `Glide`, its own element, which keeps where the fill is and
  where it is going (`GlideState`) in the element state under the bar's id. A new share starts a
  glide from wherever the fill is now, at an even pace, over `FILL_GLIDE` (`motion::MEDIUM`,
  250 ms): as long as a report's gap, so the fill keeps moving without stopping between reports.
- It starts at its first share, and with motion reduced it is always at its share.
- With no share known yet, the fill shows a sliver (a tenth) to say the work has started.
- The bar draws only; it says nothing to a screen reader. The text beside it says the progress.

## Consequences
Each progress bar on a page needs its own id, or two bars share one glide. A caller must put the
progress in text beside the bar for a screen reader. If the core reports progress less often,
`FILL_GLIDE` should grow with it, or the fill stops between reports.

## Where
- `crates/kchess-ui/src/widgets/status.rs`: `progress_bar`, `FILL_GLIDE`, `Glide`, `GlideState`
- `crates/kchess-core/src/puzzles/mod.rs`: `PROGRESS_REPORT_GAP`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `REPORT_EVERY`
