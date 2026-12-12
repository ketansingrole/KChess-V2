# 0122. The games a position search found are kept for its pages, keyed by the search and the last finished import

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A game search with a position replays games to find the ones that reached it, which can take seconds; paging through the results or changing their order would repeat that replay each time. A finished import adds games, and a database file removed or written afresh counts its imports from the first again, so the import number alone cannot tell an old file from a new one.

## Decision
`Listed` keeps the games of the last position search, keyed by the last finished import's id (`search::visible`) and the search without its order, offset and limit. Another page or order of the same search reuses them; another search, or a newly finished import, finds them again. When a database is removed or written afresh, its caller calls `Listed::forget`. Deleting a database forgets the kept games, since a database made again under the same id (the broadcast games, `master`) counts its imports from the first again.

## Consequences
Any path that removes or rewrites a database file must call `Listed::forget`, or a search could page through games from the file before. Only one search is kept at a time.

## Where
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `Listed`, `games_at`
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::delete`
- `crates/kchess-core-gamedb/src/gamedb/tournament.rs`: `GameDbService::tournament_install`
