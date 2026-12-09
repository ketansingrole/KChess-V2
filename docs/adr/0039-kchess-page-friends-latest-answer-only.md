# 0039. Following shows only the latest presence poll's and record read's answers

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The core answers presence polls and `gameLibraryOverview` reads on its own threads, in any order. The page asks who is online every 20 seconds and as it opens; on a loaded machine an earlier answer could come after a later one, and the page showed a player who had come online offline again. Likewise a record read from before a game could answer after the read since.

## Decision
`presence_polls` and `versus_reads` are `Epoch`s: each poll or read starts a turn (every chunk of one poll the same turn), and an answer is shown only if its turn is still current.

## Consequences
Any new read whose answers can overlap must check its turn the same way.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::presence_polls`
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::versus_reads`
- `crates/kchess-page-friends/src/tests.rs`: `a_player_who_comes_online_stays_online`
- `crates/kchess-page-friends/src/tests.rs`: `an_earlier_record_does_not_cover_a_later_one`
