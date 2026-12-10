# 0225. A finished arena's results are read from the top down to the page shown, at most 1,000

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess sends a finished arena's results best first, always from the top, and at most 1,000 at
once (`ResultCount`). The results are shown 25 players a page.

## Decision
`TournamentsPage::load_results` asks for every place down to the end of the page shown
(`page * RESULTS_PAGE`, capped at `MAX_RESULTS`), so a later page asks for every place above it
too. `TournamentsPage::go_to_page` reads again only when the rows already read do not reach the
page; otherwise it shows them. A finished arena's results take the standings' place
(`Open::shows_results`).

## Consequences
Places below the 1,000th cannot be shown. Paging back costs no request; paging forward reads the
whole list above again.

## Where
- `crates/kchess-page-tournaments/src/lib.rs`: `RESULTS_PAGE`, `MAX_RESULTS`, `Open::shows_results`, `TournamentsPage::go_to_page`, `TournamentsPage::load_results`
