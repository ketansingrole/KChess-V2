# 0613. The app keeps the reviews seen lately in memory and re-reads them after a reconnect without overwriting what streamed in

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core works out game reviews and keeps every one of them; the app sees them as core events
(`review:update` for a review, `review:status` for the queue's progress: the review being worked
on, the queue, the last failure). A full review holds every move's evaluation, so the app cannot
keep all of them, and views that derive something from a review must not copy or compare every
evaluation to learn whether it changed. When the app reconnects to the core, the events sent
while it was away are not sent again. A status or review read the app starts can also be
answered after an event that is newer than the answer.

## Decision
- `ReviewCache` keeps at most `REVIEWS_KEPT_IN_MEMORY` (24) full reviews, least recently seen
  dropped first; the core still has the rest. The review pinned on the board (`ReviewStore::pin`)
  is never dropped, however many others come in.
- Each review is held as an `Rc`, and a review that changes is stored as a new one, so a view
  tells whether what it worked out still holds by identity (`Rc::ptr_eq`) through
  `ReviewCache::shared` (see [0487](0487-analysis-review-memo.md)).
- `ReviewStore` counts the status events it receives (`ReviewStore::status_events`, zero before
  the queue first looks for work). `ReviewStore::read_status` keeps the status it read only when
  no status event arrived while the read was out.
- On `ClientEvent::Reconnected`, `ReviewStore::resynchronize` reads the status again and, when
  the pinned review is unfinished, asks the core for it once more (`ReviewGet`); nothing is
  reviewed again. The answer replaces the cached review only when the cache still holds the same
  version (`updated_at`) it asked from: a review that streamed in meanwhile is at least as new.

## Consequences
The store must keep handing out a new `Rc` whenever a review changes. Raising the cache size
costs memory per review kept; lowering it below the reviews a page shows at once makes them be
fetched again. Any new read the store starts must yield to an event that arrives during it, as
the status and the reloaded review do.

## Where
- `crates/kchess-ui-app/src/reviews.rs`: `ReviewCache`, `REVIEWS_KEPT_IN_MEMORY`, `ReviewStore`,
  `ReviewStore::read_status`, `ReviewStore::resynchronize`, `ReviewStore::pin`
- `crates/kchess-client/src/handle.rs`: `ClientEvent::Reconnected`
