# 0017. The Mac App Store build is recognised by its sandbox, and its updater and Stockfish download stay off

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Only the Mac App Store's KChess runs in the App Sandbox, which sets `APP_SANDBOX_CONTAINER_ID` for the app and every program it starts. The App Store updates the app and forbids downloading programs.

The App Sandbox cannot keep a chosen executable across launches, so the App Store's KChess runs
only the Stockfish it comes with.

## Decision
`app_store` is true on macOS when `APP_SANDBOX_CONTAINER_ID` is set; callers turn off the updater and the Stockfish download.

Settings → Chess engine shows only the bundled Stockfish under `app_store`, without the downloaded
one or a chosen file.

## Consequences
Anything else that downloads programs must check `app_store`.

## Where
- `crates/kchess-host/src/lib.rs`: `app_store`
- `crates/kchess-page-settings/src/engine.rs`: `SettingsPage::engine`
- `crates/kchess-ui-app/src/background.rs`: `opens_at_login_here` (under `app_store` the sandbox
  keeps KChess from writing the login entry, so Settings does not offer opening at login)
