# 0308. The Studies page's header actions sit under its tabs

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
With an account connected, the Studies page shows two tabs (on this device, Lichess). Placed
above the tabs, the actions shown on one tab and not the other moved the tabs 52 px under the
pointer that had just switched them.

## Decision
The tab pills come first, and the row of header actions (`Import PGN`, `New study`) is drawn
under them.

On the Lichess tab, Send the analysis board sits in the toolbar, over the
list of studies. Placed under the list, it moved down as the list loaded, under the pointer.

## Consequences
Switching tabs never moves the tabs. A change that adds or hides actions per tab must keep them
below the pills.

## Where
- `crates/kchess-page-studies/src/lib.rs`: `StudiesPage::render`, `StudiesPage::header_actions`
- `crates/kchess-page-studies/src/lichess.rs`: `StudiesPage::render_lichess`, `StudiesPage::render_send`
