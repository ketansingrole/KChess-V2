# 0539. A call made as a Lichess account answers its result, or `{ needsReconnect: true }`

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A call the core makes as a Lichess account can find the account with no login, or Lichess can
refuse the login (it lacks or lost a permission, as the puzzle permission can be). Reconnecting
the account is then the only thing that helps, and a frontend must tell that apart from data
without a separate error path for every call.

## Decision
`Reply<T>` is `Done(T)` or `NeedsReconnect`. On the wire `Done` is the answer itself, untagged,
and `NeedsReconnect` is the object `{ needsReconnect: true }` (`NeedsReconnect`); its schema is
`anyOf` the two, inlined, named `Reply_<T>`. Reading accepts only `true`: `needsReconnect: false`
is refused rather than read as an answer. `map`, `try_map` and `done` pass "reconnect" through
unchanged, and `done_or_reconnect!` returns `Ok(Reply::NeedsReconnect)` from the enclosing
function, so a core method made of several account calls answers the first reconnect it meets.

## Consequences
An answer type `T` must not itself be an object whose only field is `needsReconnect`, or the two
would read alike. Which errors become `NeedsReconnect` is decided where the call is made
([0102](0102-lichess-login-fallbacks.md)).

## Where
- `crates/kchess-contracts/src/types/mod.rs`: `Reply`, `NeedsReconnect`, `done_or_reconnect!`
