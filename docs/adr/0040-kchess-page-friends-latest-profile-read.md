# 0040. A later profile read replaces the one under way

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
With two profile reads overlapping, the first to end stopped the spinner while the second still read.

## Decision
`profiles_work` holds the one read under way; a later read replaces (and so drops) it, and the spinner stops when the latest one ends. A replacing read asks for everyone if the one it replaces did (`profiles_everyone`).

## Consequences
Profile reads must not run side by side.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::profiles_work`
- `crates/kchess-page-friends/src/tests.rs`: `the_spinner_shows_until_the_latest_profile_read_ends`
