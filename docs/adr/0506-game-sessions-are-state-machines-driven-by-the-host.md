# 0506. Game sessions are typed state machines the frontend drives with what it knows now

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The computer game (with its human-like play), the board game with clocks, the board clock and the
archive identity all live in `kchess-domain`, which reads no clock and starts no engine. A session
still has to charge time, decide whether the engine may move and know whether it is ready.

## Decision
Each session is a typed state machine. The frontend holds it, calls its methods with a `Host`
describing what it knows at that moment, and carries out the effects the method returns, in
order. `Host::now` is monotonic milliseconds on the frontend's clock; `Host::allowed` says
assistance is allowed, so the engine may play; `Host::ready` says the engine is ready.

## Consequences
A session never reads time or engine state itself, so it is tested by passing a `Host`. A frontend
must pass a monotonic clock (not wall time) in milliseconds, and must carry out returned effects in
the order given.

## Where
- `crates/kchess-domain/src/games.rs`: `Host`
- `crates/kchess-domain/src/games/computer.rs`: `ComputerGame`
- `crates/kchess-domain/src/games/local.rs`: `LocalGame`
