# 0601. The arena schedule lays out its bars the way Lichess does

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Players who know Lichess's tournament schedule expect the same rows in the same order. Lichess
orders arenas by group: the speeds first, in its own speed order, then rating-limited events,
then variants. It places times on whole minutes, so arenas that differ by seconds neither shift
their bars nor split into separate lanes. It packs each arena, in start order within its group,
onto the row that last held the same series when it fits, otherwise onto the first row with
room. Its bar labels are sticky (`.timeline-label { position: sticky; left: 10px }`), so a bar
that began before the scrolled-to edge keeps its name in view.

## Decision
- `group_of` ranks speeds 0, rating-limited 1, variants 2; `perf_order` follows `SPEEDS`.
- `minute_of` floors every time to its minute before it places a bar or ends a lane.
- `rows` sorts by group, start, speed and rating cap, then packs by series as above.
- `TournamentsPage::schedule_view` reads the schedule's scroll offset and pads each bar's name
  by how far the bar has been scrolled past, up to its own width; the scroll handler in
  `TournamentsPage::schedule_box` redraws on every scroll so the pinned names follow it.
- A mostly sideways scroll over the schedule stops there, so it scrolls the schedule rather than
  swiping between pages.

## Consequences
A change to the grouping, the minute rounding or the packing makes the schedule differ from the
one players see on Lichess. The pinned names cost a redraw of the page on each scroll event over
the schedule.

## Where
- `crates/kchess-page-tournaments/src/timeline.rs`: `group_of`, `perf_order`, `minute_of`, `rows`,
  `TournamentsPage::schedule_view`, `TournamentsPage::schedule_box`
