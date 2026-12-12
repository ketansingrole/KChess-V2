# 0256. The service removes `core.json` and `core.token` only while it holds the profile's lock

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`core.json` and `core.token` tell clients where the core listens and which token its `hello`
must carry. A dead core can leave them behind, and a client that trusted them could send the
token to whatever holds the socket's name. A closing core that removed them after releasing the
profile's lock could instead remove the files its successor had just written, leaving the new
core unreachable.

## Decision
`start` removes any discovery files after `Core::open` has claimed the profile and before it
binds the socket: they can only be a dead core's. The removal at close runs in the hook given to
`Core::before_release`, so the socket and both files go while the closing core still holds the
lock, before a successor can bind the same socket path and write its own.

For the same reason the socket file itself is removed before binding: `Listener::bind` on Unix
removes whatever socket file is at the path, since its caller holds the profile's lock and a file
there can only be left by a core that died. Anything in its place that cannot be removed is
returned as the error, not the failed bind after it.

## Consequences
Discovery files must never be removed after the profile's lock is released, nor written before
it is held.

## Where
- `crates/kchess-service/src/server.rs`: `start`
- `crates/kchess-core/src/facade.rs`: `Core::before_release`, `Core::shutdown`, whose hooks run
  after the database closes and before the profile's lock is released
- `crates/kchess-client/src/transport.rs`: `Listener::bind`
- `crates/kchess-core/tests/core/profile_lock.rs`: test
  `cleanup_before_release_runs_while_the_profile_is_still_held` (a successor that claimed the
  profile first could already have written its own files, which a removal after the release took
  away, 2026-11-23)
