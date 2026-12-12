# 0010. A Chess.com sync reads months newest first, and a month or index without its list is an error

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Only the newest games are kept (`MAX_GAMES`). An archive index answered without its list was once read as empty, and the sync marked the player synced with nothing read. A past month answered without its list of games was imported as empty, marked complete, and never asked for again, so its games never arrived.

## Decision
`run` walks the months newest first; once enough games are fetched, older months are marked read without being downloaded. `listed_months` and `read_month` fail with "Chess.com sent an answer KChess cannot read." when the `archives` or `games` list is missing; an empty list is read as empty.

`save_archive` writes a month's games and its validators in one transaction, so a month is never
marked read (or complete) without its games.

## Consequences
A missing list must never be treated as an empty one, because ended months are never asked for again once complete.

## Where
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::run`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::listed_months`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::read_month`
- `crates/kchess-core-chesscom/tests/chesscom/chesscom_sync.rs`: `a_month_without_its_games_is_asked_again`
- `crates/kchess-core-chesscom/tests/chesscom/chesscom_sync.rs`: `an_archive_index_without_its_list_is_not_a_sync`
- `crates/kchess-core-store/src/store/chesscom.rs`: `save_archive`
