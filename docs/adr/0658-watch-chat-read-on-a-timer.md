# 0658. The Watch page reads a watched game's chat every 15 seconds while it goes on and once after it ends, and only the latest read counts

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess sends someone watching a game no chat line: the spectators' chat reaches a watcher only
by reading it (`/api/game/{id}/chat`, ADR 0381). Waiting for a move to read it again would miss
what is said during a long think, which brings no move. Once a game finishes, people still say
something about its end, and then the chat no longer changes much. Reads overlap: one asked for
an earlier game, or before a later read, can answer after it.

## Decision
- `WatchChat::frame` asks for a read whenever the watched game changes, dropping the lines shown
  for the game before.
- While the game goes on, `WatchChat::tick` asks again every `EVERY_SECONDS` (15 seconds), whether
  or not a move came.
- Once the game is finished, one last read is asked for; after it `WatchChat::next_due` answers
  none, so the page's timer stops.
- Every read carries a turn. `WatchChat::settle` keeps an answer only when it is the latest read
  of the game still watched; a failed read keeps the lines shown. `WatchChat::clear` moves the
  turn on, so a read on its way when nothing is watched any more no longer counts.

## Consequences
A change to when the chat is read must keep reading it while no move comes, and keep the read
after the game ends. Every read is a request to Lichess: shortening `EVERY_SECONDS` adds a request
per watched game. A new way to answer a read must go through `settle`, or an old answer can
replace a newer one.

## Where
- `crates/kchess-domain/src/watch_chat.rs`: `EVERY_SECONDS`, `WatchChat`, `WatchChat::frame`,
  `WatchChat::tick`, `WatchChat::next_due`, `WatchChat::settle`, `WatchChat::clear`, `Read`
- `crates/kchess-page-watch/src/games.rs`: `read_chat`, `request_chat`, `clear_chat`
