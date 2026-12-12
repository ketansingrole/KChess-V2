# 0100. A logout or account removal ends the work started before it, through login and account epochs

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess work outlives the call that started it: a game sync walks back through pages, a profile
read waits on the network, the Following list downloads every connected account's follows, and
adding players from it is a second, separate call. A logout or an account's removal can land in
between, and whatever that work then writes would belong to an account that is gone.

## Decision
- `Lichess` holds a login epoch (moved by a logout, `invalidate_login`, and by `reset`) and an
  epoch per lowercased account (moved by `cancel_account_syncs`, which also forgets the account's
  in-memory profile and its running sync). Work notes the epoch it started under and discards its
  result when the epoch has moved.
- Every `LichessStore` write takes `current`, the caller's "still signed in" check, and the store
  reads it again right before it writes. `save_games_page` saves a page of games and the reviews
  Lichess returned with them in one transaction, and `save_login` saves the encrypted token and
  the connected account together, so neither half lands without the other.
- `fetch_lichess_reviews` writes nothing until the download is over and refuses it when the
  account's epoch moved meanwhile, then saves the reviews and marks the games checked through
  `LichessStore::save_reviews` and `LichessStore::mark_checked` with `current`.
- `followed_users` checks the login epoch after the download: a list fetched across a logout is
  refused. It keeps each followed player's whole profile, with the epoch that produced the
  snapshot (`last_following_epoch`), so `prime_profiles`, called later, writes nothing when a
  logout came in between.
- Cached profile reads (`cached_fetch`) are keyed by the account epoch, and their result is
  refused when the epoch moved during the request.
- `Policy` counts each request and its body's bytes against a lowercased account and kind,
  with the account's usage epoch when the work started; `forget_usage` moves the epoch of
  accounts logged out, removed or cleared, so traffic still arriving for them is not counted.
- In the app, signing out starts every page afresh at Home (`restart_pages`), so nothing a page
  kept for an account outlives it.
- `sync_games` copies the account epochs before it reads the accounts, so data cleared after the
  copy resets a cursor read under the old epoch, and that account's sync stops rather than going
  on from the old cursor.
- A sync started after `cancel_account_syncs` (which forgets the running one in `syncs`) can run
  beside the old one for a while; both check the epoch before every write, so only the current
  one saves games or moves the cursor. A caller waiting on the forgotten run still gets its answer.
- Reviews follow the same rule: a logout or account removal must not let an interrupted review
  restore the account's deleted data. `Reviews::discard_account_reviews` moves
  `State::review_epoch`, drops the accounts' queued reviews, and cancels and marks discarded the
  pending ones and the one running, so its output is dropped. `Reviews::request_review` stores
  nothing for a request whose account is already gone (sent just before its logout or removal) or
  whose epoch moved while it read storage, and links its game through `write_review_if`, which
  checks the epoch again before it writes.
- The tests' in-memory store (`MemoryStore`) answers `current` as the real store does:
  `write_api_cache` skips a write a logout overtook and returns success, as
  `kchess-core-lichess`'s adapter does (the account's cache is gone with it), while the other
  writes refuse with a cancellation.
- A Chess.com account's removal follows the same rule: `remove_chesscom_account` discards the
  account's reviews (`Reviews::discard_account_reviews`) before it deletes the account's games, so
  a running review cannot write them back. The order must stay.

## Consequences
A new Lichess write takes `current` and passes it to the store; a new long-running read notes
the epoch it started under and checks it before it saves or caches anything. A store method
that writes in pieces must do so in one transaction. `dismissed_friends` returns lowercase
usernames, as the Following list compares them.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess`, `LichessStore`, `Lichess::account_epoch`, `Lichess::invalidate_login`, `Lichess::cancel_account_syncs`, `Lichess::followed_users`, `Lichess::prime_profiles`
- `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `Lichess::sync_games`,
  `Lichess::sync_account`, `Lichess::run_sync`
- `crates/kchess-core-lichess/src/lichess/adapters.rs`: `DbLichessStore::save_games_page`,
  `DbLichessStore::save_games_cursor`, `DbLichessStore::save_synced_play_time`,
  `DbLichessStore::save_reviews` (each checks `current` through `unless_cancelled` once the
  database admits the write; games with their reviews, and a batch of reviews, are one
  transaction, so a cancelled or failed batch keeps the previous reviews),
  `DbLichessStore::write_api_cache` (a write a logout overtook is skipped and succeeds: the
  account's cache is gone with it)
- `crates/kchess-core-lichess/src/lichess/reviews.rs`: `fetch_lichess_reviews`
- `crates/kchess-core-lichess/src/lichess/policy.rs`: `Usage`, `Policy::usage`, `Policy::epoch`, `Policy::forget_usage`
- `apps/gpui/src/shell.rs`: `restart_pages`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `LichessClient::counted` (reads the account's usage epoch when the caller is made)
- `crates/kchess-core-lichess/src/lichess/oauth.rs`: `Lichess::save_login` (refuses to save a login
  when a logout ran since it began, checked before and inside the store's save)
- `crates/kchess-core-engine/src/engine/review/service.rs`: `Reviews::discard_account_reviews`,
  `Reviews::request_review`
- `crates/kchess-core-testkit/src/lichess_http.rs`: `MemoryStore`
- `crates/kchess-core-engine/src/engine/review/store.rs`: `ReviewStore::write_review_if`,
  `ReviewStore::mark_checked_if` (each reads `current` once the database admits the write, in
  `Database::write_admitted`'s prepare; when it no longer holds nothing is written, and
  `write_review_if` answers None, `mark_checked_if` false)
- `crates/kchess-core-lichess/tests/lichess/lichess_accounts.rs`:
  `data_cleared_while_the_play_times_are_read_stops_the_sync` (regression of 2026-11-15: the sync
  once took the account's epoch only after waiting on the players' play times, so data cleared
  meanwhile went unseen and the sync went on from the cursor read before the clear;
  `Lichess::sync_games` now copies the epochs first)
- `crates/kchess-core/src/facade/chesscom.rs`: `remove_chesscom_account`
