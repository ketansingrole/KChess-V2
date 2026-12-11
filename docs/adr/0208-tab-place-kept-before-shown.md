# 0208. A tab chosen in Quick Pick is kept before its page is shown

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A page made for the first time opens at the tab its preference keeps (`PageTab::stored`). A tab
chosen in Quick Pick must win, whether the place makes the page or shows one already made.

## Decision
A tab place's command stores the tab (`PageTab::store`) first, then shows the page
(`shell::show`) and has it show the tab.

## Consequences
Swapping the two steps opens a page made by the place at the previously kept tab. A place that
shows a tab without keeping it would need the page to ignore its preference instead.

## Where
- `crates/kchess-ui-nav/src/page.rs`: `tab_places`, `PageTab`
- `crates/kchess-ui-nav/src/shell.rs`: `show`
