# 0226. Tournaments' header keeps its controls in place and its key at least two entries wide

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
When the schedule fails to load, the list offers Try again in Refresh's place. The schedule's
colour key needs room for two of its entries a line, and names the colours of a listed schedule.

## Decision
- Refresh is the first of `TournamentsPage::header_controls`, so the filter and Create arena
  keep their places when it is left out.
- The key's lead is at least 320 px wide and shows only once a schedule is listed; the controls
  are one group that wraps below the key rather than squeezing it into a column.
- Create arena stays in the header while an event is open.

## Consequences
On a narrow window the controls take a line of their own under the key.

## Where
- `crates/kchess-page-tournaments/src/lib.rs`: `TournamentsPage::header_controls`, `TournamentsPage::render`
- `crates/kchess-page-tournaments/src/timeline.rs`: `legend`
