# 0347. xtask's release tooling works on the repository `GH_REPO` names

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
CI sets `GH_REPO` to the repository it runs in, and `gh` reads it; the release tooling must call
the same repository `gh` does.

## Decision
`repository` answers `GH_REPO` when it is set and not empty, else KChess's (`kchess_delta`'s
`REPOSITORY`).

## Consequences
Code that calls GitHub for the release tooling takes the repository from `repository`, never the
constant.

## Where
- `tooling/xtask/src/util.rs`: `repository`
