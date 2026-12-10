# 0131. The live game's state keeps only the latest answer to each kind of request

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core answers the online page's requests in any order. A challenge list read before a
challenge arrived, answered after it, hid that challenge; the list the core pushes is newer than
any read in flight. Each call to stay connected waits for the joined tournaments before naming
an account, so after two quick account switches the first account's stream opened last. A check
for a game in progress is repeated after a reconnect, and an answer about engine help may be
older than a report the core has pushed since.

## Decision
Each kind of request carries a turn: `challenge_reads` (also moved on by every pushed list or
received challenge), `stay_connected_turns`, `ongoing_loading`, `resumes` for `resumeOnline`,
and `assistance_reports` counting the `online:assistance` reports seen. An answer whose turn is
no longer current is dropped.

## Consequences
A new request of one of these kinds, or a push that replaces its answer, must move its turn on.
An answer that arrives late is lost, never merged.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState`, `resume_quietly`
- `crates/kchess-page-online/src/state/challenges.rs`: `OnlineState::stay_connected`, `OnlineState::load_challenges`
- `crates/kchess-page-online/src/state/assistance.rs`: `OnlineState::read_assistance`
- `crates/kchess-ui-board/src/testing.rs`: `follow_assistance`, `Reports`
