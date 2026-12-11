# 0101. A single Lichess game is exported anonymously through the ids export, and kept once finished

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`/game/export/{id}` sends a request without an account to Lichess's sign-up page, while the
export of ids (`POST /api/games/export/_ids`) answers without one. Opening one game on the
analysis board should not wait behind bulk exports, and should still work without a connection
for a game opened before.

## Decision
`export_game` posts the id to `/api/games/export/_ids` anonymously, outside the bulk export
lane. Every fetched game is kept in the API cache (under `EXPORTED_GAME_CACHE`); a kept game
whose PGN records a decided result (`finished_pgn`) opens from the copy without asking Lichess,
since a finished game does not change, and any kept copy is served when the fetch fails. A PGN
longer than `MAX_PGN_UTF16_UNITS` UTF-16 units is refused.

The API cache keeps the `EXPORTED_GAMES_KEPT` (200) most recently fetched exported games; an
older one is dropped when a newer one is written (`write_api_cache`).

## Consequences
An unfinished game is always asked for again while there is a connection.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::export_game`, `finished_pgn`, `MAX_PGN_UTF16_UNITS`
- `crates/kchess-core-store/src/store/games.rs`: `EXPORTED_GAME_CACHE`, `write_api_cache`
