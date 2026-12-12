# 0400. Tests serve HTTP through one scripted loopback server, faults included

Status: Accepted, 2026-12-11.

## Context
The core crates' tests had a scripted loopback server (`kchess-core-testkit`'s `loopback_http`),
but it could only answer a request whole, stream it, gate it or hang. Tests that needed a socket
fault (headers then a body that never comes, half a body then a close, a peer that never
answers) bound their own listener and wrote raw HTTP: eight servers, each with its own request
reader and its own way to end a connection. `kchess-core-base`'s tests could not use the shared
server at all, because `kchess-core-testkit` builds on `kchess-core-base`.

## Decision
- There is one async loopback server, `kchess_testkit::loopback`, in the test helpers' crate
  that no core crate is below, so every crate's tests reach it. The blocking `kchess_testkit::Server`
  is the same server for handlers that answer on a thread (the stand-ins): both accept and read
  requests through `loopback::accept`.
- A fault is a reply described as steps, `Reply::Script(Vec<Step>)`: `Send` writes bytes as
  given, `Stall` keeps the connection open and silent for good, `Close` ends the connection at
  once. A script that runs out of steps ends as any complete answer does: it waits for the client
  to hang up ([0061](0061-kchess-testkit-loopback-client-hangs-up-first.md)).
- `Stall` and `Reply::Hang` wait on no timer: a test on tokio's paused clock advances to its own
  deadlines, never to the server's.
- A request is recorded after its handler has run, under the handler's lock: a test that waited
  for a request sees what its handler did (a stream's sender stored), and the requests in the
  order they were handled. Recorded before, a test on a multi-thread runtime read the sender
  before it was stored (`a_stalled_assistance_update_never_overrides_a_newer_one`, CI
  2026-11-24).
- `REQUEST_WAIT` (30 s) is a ceiling for a request that never comes, not a pause: a loaded
  Windows runner filtering 127.0.0.1 took over 5 s to deliver one.
- `serve` hands its handler to a function that is not generic, so the server's tasks are
  compiled once rather than once per test's handler (297 copies were most of the core tests'
  build).
- The Lichess fixtures' HTTP client (`http_client`) is built with no proxy, so a proxy set in
  the test machine's environment never carries requests meant for the loopback fixtures.
  `kchess_core_testkit::lichess_http` re-exports the shared loopback server for the Lichess and
  core tests.

## Consequences
A new socket fault is a new `Step`, not a new server. Three servers stay apart, because they are
not one answer per connection: `lichess_bad_networks.rs` relays bytes through a simulated link
(latency, bandwidth, resets and outages applied to live connections), answers many requests on
one kept-alive connection, and speaks HTTP/2. The compression benchmark
(`examples/http_compression.rs`) paces a body at a link's bandwidth and counts the bytes as it
writes them.

## Where
- `crates/kchess-testkit/src/loopback.rs`: `Reply`, `Step`, `Fixture`, `serve`, `REQUEST_WAIT`
- `crates/kchess-testkit/src/lib.rs`: `Server`
- `crates/kchess-core-lichess/tests/lichess/lichess_bad_networks.rs`
- `crates/kchess-core/examples/http_compression.rs`
- `crates/kchess-core-testkit/src/lichess_http.rs`: `http_client`
