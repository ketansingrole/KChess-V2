# 0300. A link to a live Lichess game acts on the page the shell has already opened

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The shell opens Play on Lichess before it follows a `Link::OnlineGame` to it. Opening the page
again from inside the follow, which runs in the page's own update, read the page while it was
being updated and panicked.

## Decision
`open_game` only opens the game on the online state, and only when that game is not already
being played on the board (which needs no new stream). It never opens the page.

## Consequences
Code reached from `PageView::follow` must not open or read its own page through the shell.

## Where
- `crates/kchess-page-online/src/lib.rs`: `open_game`, `OnlinePage::follow`
- `crates/kchess-ui-nav/src/link.rs`: `follow`
