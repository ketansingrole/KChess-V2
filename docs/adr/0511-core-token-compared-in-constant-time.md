# 0511. The core's token is compared in time that does not depend on where it differs

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A client proves itself to the core with the token from `core.token` in its first frame. Comparing
with `==` stops at the first differing byte, so the time an answer takes would tell another local
process how much of a guess was right.

## Decision
`same_token` checks the lengths, then folds the XOR of every byte pair, so it reads both tokens to
the end whatever they hold. The service's handshake uses it.

## Consequences
The token check must not be replaced by `==` or any comparison that returns early.

## Where
- `crates/kchess-client/src/discovery.rs`: `same_token`
- `crates/kchess-service/src/server.rs`: the `hello` handshake that calls `same_token`
