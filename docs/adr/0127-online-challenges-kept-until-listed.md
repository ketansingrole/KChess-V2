# 0127. A challenge opened by its link or just received stays listed until Lichess lists or answers it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess lists only the account's own challenges, so each list it sent after a challenge was
opened by its link hid that challenge. A newly received challenge's notification offers Accept
and Decline, and its buttons look the challenge up before the inbox's next update.

## Decision
Challenges opened by their link are kept in `opened_challenges` and put first in the list until
answered. A received incoming challenge is added to `challenges` at once, before it is notified.

## Consequences
Replacing the challenge list must go through `set_challenges`, and the notification must stay
after the challenge is added.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::receive`, `OnlineState`
- `crates/kchess-page-online/src/state/challenges.rs`: `OnlineState::set_challenges`, `OnlineState::open_challenge`
