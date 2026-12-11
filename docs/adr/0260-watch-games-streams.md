# 0260. Watch's games streams follow Lichess's limits, reopen to drop a board, and keep early updates

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The Watch page follows live games through Lichess's games streams, opened by the core with
`watchPlayersGames` (the followed players' games against each other) and `watchGames` (the
boards watched side by side). Lichess streams the games of at most 300 users. Its stream of
games by id takes more games in but never lets one go, so a removed board would stay in it and
go on counting against its limit until no board could be added. Lichess names a game's players
by their ids, lower case, not as the player spells their name. Updates reach the page as events,
and one can arrive before the request that opened its stream has answered with the session it
belongs to.

## Decision
- The followed players sent to `watchPlayersGames` are the first `LICHESS_MOST_STREAMED_PLAYERS`
  (300).
- Removing a board, while others remain, reopens the boards' stream without it rather than
  leaving it in the open one; the last board removed closes the stream.
- Games picked while the boards' stream is starting are added to it once it has answered.
- A games update whose session is not yet known is kept, the newest `MOST_EARLY_UPDATES_KEPT`
  (8) of them, and replayed once a stream's session is known; the feed keeps early frames the
  same way.
- The Following tab shows a streamed player's name as the followed list spells it, matched
  without regard to case, and lists a followed player playing someone else only when they are
  not already in one of the listed games.

Followed players' presence is kept by their lower-case name (`WatchPage::presence`), inserted
and looked up with `to_lowercase`, matching names without regard to case.

## Consequences
A change that removes a game from the open boards' stream in place must first find Lichess
letting it go. Raising the followed players past 300 needs a second stream. An update that
comes more than eight updates before its session's answer is lost.

## Where
- `crates/kchess-page-watch/src/games.rs`: `WatchPage::follow_players_games`,
  `WatchPage::receive_games`, `WatchPage::replay_early_games`, `WatchPage::remove_board`,
  `WatchPage::start_boards`, `WatchPage::following_rows`
- `crates/kchess-page-watch/src/feed.rs`: `WatchPage::receive`
- `crates/kchess-page-watch/src/lib.rs`: `WatchPage::presence`
- `crates/kchess-page-watch/src/lists.rs`: `WatchPage::friends_list`
