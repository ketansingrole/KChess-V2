# 0013. A Chess.com player's name is spelled as their profile URL spells it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Chess.com's profile `username` is lowercase, while the profile's `url` ends with the name in its own case.

## Decision
`spelled` takes the last segment of the profile's `url` when it matches the name case-insensitively, else the name as asked.

## Consequences
Requests use the lowercase name; what is stored and shown uses the spelled one.

## Where
- `crates/kchess-core-chesscom/src/chesscom.rs`: `spelled`
