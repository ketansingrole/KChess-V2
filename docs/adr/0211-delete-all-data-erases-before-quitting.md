# 0211. Delete all data erases the profile before KChess quits

Status: Accepted, 2026-12-10. Supersedes the part of 0082 that leaves the files until the core
closes.

## Context
Under ADR 0082, Delete all data marked the profile, signed out and removed the keychain key, and
left the files until the core closed as KChess quit. A crash or a forced quit in between left the
games, the settings and the logs on disk until KChess next started, which might be never.

## Decision
- `deleteAllData` erases the profile before it answers: once the logins are gone it closes the
  database and the game databases, which releases their files on Windows too, and removes
  everything in the profile but its lock and the mark (`ProfileClaim::erase_keeping_the_mark`).
- The mark stays until the core closes: what is written between the answer and the quit (a log
  line, the window's place) is erased then, and anything a running process still held (an
  engine's executable on Windows) is tried again at the next start, as before.
- Calls that reach the closed databases in that moment fail with "The database is closed."; the
  app is already quitting.

## Consequences
Deleting no longer depends on KChess quitting cleanly. The core answers more slowly, by the time
its databases take to close.

## Where
- `crates/kchess-core/src/facade/system.rs`: `delete_all_data`
- `crates/kchess-core-base/src/profile_lock.rs`: `erase_keeping_the_mark`, `erase_if_asked`
- `crates/kchess-core/tests/core/delete_all_data.rs`
