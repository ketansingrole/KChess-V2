# 0394. A game fetched to open on the analysis board opens only while it is the latest asked for

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Pages open games on the analysis board that must first be fetched: from Lichess, from a game
database through the core, or from the opening explorer. The fetches answer in any order, so a
player who asked for game A and then game B saw B open and then A open over it. Anything else put
on the board in the meantime (a position, a pasted PGN, a study) was likewise replaced by a fetch
that answered late.

## Decision
One `Opens` global (a `kchess_ui_app::loading::Epoch`) numbers the games asked to open. A page
calls `start_open` before it fetches, which makes every earlier fetch stale, and opens the
answer only if `is_latest_open` still holds for its turn. It keeps the fetch with `hold_open`
rather than detaching it, so the next `start_open` drops the task and cancels the fetch.
Putting anything else on the board (`replace` on the analysis page) calls `supersede_opens`,
which makes every fetch in flight stale.

## Consequences
Every page that fetches a game to open must go through `start_open`, `is_latest_open` and
`hold_open`; one that fetches and opens on its own can again open an older game over a newer
one. Every way of putting something on the board must pass through `supersede_opens`.

## Where
- `crates/kchess-ui-board/src/analysis.rs`: `Opens`, `start_open`, `is_latest_open`, `hold_open`, `supersede_opens`, `open_database_game`
- `crates/kchess-page-analysis/src/load.rs`: `replace`
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::open_game`
