# 0627. The Watch page asks for a feed only once the one before has answered, and stops only the sessions it knows of

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core follows one feed at a time: a TV channel, a game or a broadcast round
([0171](0171-lichess-spectator-one-session.md)). Two requests sent together could reach it in
either order. Under load the older one then started last, replacing the feed the page waited
for, and was stopped as stale, leaving none. A bare stop handled after a newer watch began would
end that newer one instead ([0110](0110-core-api-online-and-spectate.md)). The page can move on
(a new target, a stop) while the core is still starting a feed it asked for.

## Decision
- `WatchPage::start_feed` waits, through `WatchPage::next_feed`, for the feed asked for before to
  have been answered (`FeedStarted`, held in `feed_started`) before asking for the next; the
  sender it returns is dropped once the core has answered.
- A feed the core answers after the page moved on (its epoch no longer current) is stopped at
  once with `stop_watching`, and its failure, if it failed, is dropped.
- `WatchPage::stop` stops only the sessions the page holds (`session`, `round_session`), each by
  its number; one still starting is stopped when its answer comes.

## Consequences
Switching feeds quickly costs one round trip per switch, in order. Any new way to start a feed
must go through `start_feed`, and any way to stop one must name its session.

## Where
- `crates/kchess-page-watch/src/feed.rs`: `WatchPage::start_feed`, `WatchPage::next_feed`,
  `WatchPage::stop`, `FeedStarted`, `stop_watching`
