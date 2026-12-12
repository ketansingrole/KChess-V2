# 0686. A pager shows the first, last and neighbouring pages with gaps, so any number of pages keeps one short row

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lists such as a database's games run to thousands of pages. A button per page would make a row
wider than any window, and building it would cost a step per page on every draw.

## Decision
The pager shows previous, the first page, the pages either side of the current one, the last page
and next, with "…" wherever pages are left out (`pager_slots`). It takes the same few steps for
any number of pages: at most five pages are chosen, sorted and joined, never one per page. It may
also say which items show ("21–40 of 4,512 games", `page_range`) at the row's start and offer the
page size before the buttons.

## Consequences
A change to the pager must keep its work and its row independent of the number of pages.

## Where
- `crates/kchess-ui/src/widgets/pager.rs`: `pager_slots`, `PagerSlot`, `page_range`, `Pager`
