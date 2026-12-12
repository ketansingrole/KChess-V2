# 0720. The Database page's download row keeps three weights, and Manage is always in it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The Database page offers five ways to add games: import a file, a player's games, a Lichess
month, the broadcast games and the engine games. Five equal buttons in one row give none of them
more weight than the others, though importing is the page's main action. The broadcast and engine
downloads are large (their labels, `MASTERS_LABEL` and `TCEC_LABEL`, carry their sizes), so a
player wants to see what the databases already take before the first download.

## Decision
`DatabasePage::render_downloads` draws three weights: the import card as the main action, one
Add games menu beside it holding the four downloads with their sizes in their names, and Manage
at the row's end. The Add games menu is hidden while the page is busy; Manage is drawn always, so
every database's size is found before the first download.

## Consequences
A new way to add games goes into the Add games menu, not a new button in the row. Manage must
stay reachable while the page is busy and with no database yet.

## Where
- `crates/kchess-page-database/src/draw.rs`: `DatabasePage::render_downloads`
- `crates/kchess-page-database/src/lib.rs`: `MASTERS_LABEL`, `TCEC_LABEL`
- `crates/kchess-page-database/src/manage.rs`: `open`
