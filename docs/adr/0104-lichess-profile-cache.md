# 0104. Lichess profiles are kept in memory for five minutes and served from the persisted copy when Lichess cannot be reached

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Profile and rating-history data on Lichess changes slowly, and the profile pages ask for it on
every visit, often from several places at once. Without a connection the player still wants to
see the profiles they looked at before.

## Decision
- `cached_fetch` answers from memory while an entry is younger than `PROFILE_TTL` (five
  minutes), which saves a round trip per visit; otherwise it asks the network and persists the
  answer (`write_api_cache`).
- Concurrent callers for the same key and account epoch share one network request (`pending`).
  When the map grows past 256 cells, cells no caller still holds are dropped: every caller was
  cancelled, so the next one may start over.
- When Lichess cannot be reached (any failure but "not found"), the last persisted copy is
  served, of any age: there is deliberately no freshness bound after a long time offline. Its
  `fetched_at` travels with `cached_profile` (`profile_fetched_at`) so the interface can say how
  old it is where that matters.
- The memory cache holds at most `PROFILE_CACHE_MAX` entries and evicts the oldest: it is a
  convenience, not a record.

## Consequences
A caller of `cached_fetch` may receive old data and must not treat it as fresh; one that needs
the age reads it from `cached_profile`. Changing the five minutes changes how often each profile
visit reaches Lichess.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::cached_fetch`, `Lichess::fetch_and_cache`, `Lichess::remember`, `Lichess::cached_profile`, `PROFILE_TTL`, `PROFILE_CACHE_MAX`
- `crates/kchess-core-lichess/src/lichess/social.rs`: `Lichess::activity`, so the Following
  timeline and a player's page share one read
- `crates/kchess-core-lichess/src/lichess/fide.rs`: `Lichess::fide_player`, `Lichess::fide_ratings`
  (FIDE players and histories are cached as a profile is;
  [0659](0659-fide-players-read-from-lichess-and-cached-outside-accounts.md))
