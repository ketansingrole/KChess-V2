# 0509. The Lichess game sync walks back from its cursor a page at a time, and re-reads unfinished games by ID

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's games export (`/api/games/user/{name}`) filters by `since` in milliseconds and answers
newest first, at most `max` games per request. A sync that asked once from its cursor would
silently lose games after a long gap between syncs. The clocks of KChess and Lichess can disagree,
so a cursor taken from KChess's clock can sit a little after a game Lichess dates earlier. A game
still being played when it is exported is saved later, when it ends, but its creation time may
then lie before the next sync's window. Lichess analyses a finished game only when asked, often
soon after it ends.

## Decision
- `run_sync` asks from the account's cursor less `SYNC_OVERLAP_MS` (60 s), in pages of
  `SYNC_PAGE` (1000) games, and walks back with `until` set to the oldest game of the page before.
  It stops at a short page, at a page whose oldest game is not older than the bound, or at
  `MAX_GAMES`. The cursor saved afterwards is the time the sync started.
- Unfinished games are kept in `pending_game_sync`, and every sync first re-reads them by ID
  (`refresh_pending_games`, `/api/games/export/_ids`, 300 to a request). An ID Lichess does not
  return stays pending; a failed request fails the sync before its cursor moves.
- A finished game counts as checked for Lichess's analysis (`mark_checked`) once Lichess returned
  a review of it, or once it ended more than `ANALYSIS_SETTLED_MS` (a day) ago. Lichess's
  analysis of synced games is asked through the same export by ID, at most `MAX_REVIEW_IDS` (300)
  games to a request.
- A game record is in progress by JavaScript's truth of its `status`, as Lichess sent it
  (`kchess_domain::records::games::is_game_in_progress`).

## Consequences
The overlap downloads a few games twice; saving them is an upsert. A sync stopped part way moves no
cursor, so the next one walks the same window again. A change to the page walk must still reach
every game since the cursor, up to `MAX_GAMES`.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `SYNC_PAGE`, `SYNC_OVERLAP_MS`, `ANALYSIS_SETTLED_MS`, `Lichess::run_sync`, `Lichess::fetch_games_page`, `Lichess::refresh_pending_games`, `is_game_in_progress`
- `crates/kchess-core-store/src/store/games.rs`: `pending_game_ids`, `keep_pending`
- `crates/kchess-core-store/src/store/reviews.rs`: `mark_checked`
- `crates/kchess-core-lichess/src/lichess/reviews.rs`: `MAX_REVIEW_IDS`, `fetch_lichess_reviews`
