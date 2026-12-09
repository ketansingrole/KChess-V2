# 0017. The Mac App Store build is recognised by its sandbox, and its updater and Stockfish download stay off

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Only the Mac App Store's KChess runs in the App Sandbox, which sets `APP_SANDBOX_CONTAINER_ID` for the app and every program it starts. The App Store updates the app and forbids downloading programs.

## Decision
`app_store` is true on macOS when `APP_SANDBOX_CONTAINER_ID` is set; callers turn off the updater and the Stockfish download.

## Consequences
Anything else that downloads programs must check `app_store`.

## Where
- `crates/kchess-host/src/lib.rs`: `app_store`
