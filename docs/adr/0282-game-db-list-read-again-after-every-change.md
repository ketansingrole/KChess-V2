# 0282. The game database list is read again whenever an import, download or edit ends, and deletes and renames go through `Live::write`

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core reports an import's progress as `gamedb:progress` events and answers the import's own
request separately. The two arrive in either order, and a status read taken earlier may still say
an import is busy after it ended.

A failed or cancelled download does not undo its work: the months it already added stay in their
database.

Deleting two databases one after the other, with the answers coming back the other way round,
listed the second database again: the older answer replaced the newer list.

## Decision
`GameDb` treats a terminal progress event as the end of the import whatever an earlier read said
(it clears `busy`), and reads the list again when the event says `Done`; `GameDb::run` reads it
again when the request answers, whether it worked, failed or was cancelled. Either signal alone
is enough to list the new or grown database.

`GameDb::delete` and `GameDb::rename` send their calls through `Live::write`, which adopts the
answer only when no later edit was sent before it came. A rename's refusal (a name another
database has, say) is returned to its caller to show; it is not stored as the import card's error.

## Consequences
Removing either refresh brings back a list that misses a finished import in one of the two
orders. A failed run still refreshes, so partial downloads show. A new edit of the database list
must go through `Live::write`, not a plain request followed by a refresh.

## Where
- `crates/kchess-ui-data/src/game_db.rs`: `GameDb::progressed`, `GameDb::run`, `GameDb::delete`, `GameDb::rename`
- `crates/kchess-ui-app/src/live.rs`: `Live::write`
