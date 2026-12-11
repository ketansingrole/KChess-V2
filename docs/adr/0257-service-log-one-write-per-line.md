# 0257. The service log writes each line in one write and starts afresh beyond 5 MiB

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The service log is an unbuffered file. `writeln!` on it writes each formatted piece separately,
so lines logged from several threads could interleave.

## Decision
`ServiceHost`'s `log` formats the whole line, redacted, and writes it with one `write_all`. The
log is truncated on start when it is over `LOG_LIMIT` (5 MiB).

## Consequences
Logging must not move to `writeln!` or piecewise writes on that file.

## Where
- `crates/kchess-service/src/server.rs`: `ServiceHost`
