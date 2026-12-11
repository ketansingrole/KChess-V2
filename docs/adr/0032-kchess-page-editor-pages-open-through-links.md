# 0032. A page opens another page through the shell's links, never naming it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The board editor's Play Stockfish and Play a friend here open the Computer and Local pages; on Following, a player's name opens Players, Watch and Challenge open Watch and Play on Lichess, and Games opens Game history.

Play on Lichess opens Watch, Players and Tournaments, and the computer game, through the shell.

The Books page's Edit position sends the board's position to the board editor
(`Link::EditPosition`), and Analyse opens it on the analysis board.

A page names what it wants shown (a played game in Game history, the mistakes on Practice, the
puzzles missed) as a `Link`; the page that shows it answers through `PageView::follow`.

## Decision
Each goes through the shell (`kchess_ui_nav::link`: `follow(Link::...)`), and the page crate never names the other page or depends on its crate.

## Consequences
Page crates stay independent of each other. A new way to open another page adds a `Link` and follows it; the tests check the links followed (for example `Computer:` and `Local:` in the editor's tests), not the other page.

## Where
- `crates/kchess-page-editor/src/lib.rs`: crate root
- `crates/kchess-page-friends/src/lib.rs`: crate root
- `crates/kchess-page-players/src/lib.rs`: crate root, `PlayersPage::act`
- `crates/kchess-page-tournaments/src/lib.rs`: crate root, `TournamentsPage::run`
- `crates/kchess-page-tournaments/src/event.rs`
- `crates/kchess-page-online/src/lib.rs`: crate root
- `crates/kchess-page-books/src/lib.rs`: crate root
- `crates/kchess-page-books/src/panel.rs`: `Link::EditPosition`
- `crates/kchess-ui-nav/src/link.rs`: `Link`, `follow`
