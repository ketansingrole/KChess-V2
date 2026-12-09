# 0043. Following reads every profile afresh every five minutes, to tell whose games are new

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A followed player's profile tells whether they have games the last sync did not download: a play time that grew shows as new games. Saved profiles answer at once; the rest are asked of Lichess in one request per thousand players (`PROFILES_CHUNK`).

## Decision
`load_profiles` takes saved profiles first and asks Lichess only for those older than `PROFILE_FRESH_MS` (an hour), except every `PROFILES_EVERY` (300 s), when it asks for everyone. `cause` records why each read started, for the tests.

## Consequences
Skipping the round of everyone would leave the New badge and Sync all's count stale for up to an hour.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `PROFILES_EVERY`
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::load_profiles`
