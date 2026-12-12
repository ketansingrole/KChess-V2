# 0616. A Stockfish download asks the disk for 200 MB of room

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Downloading Stockfish takes an archive of about 50 MB and the program it unpacks, both on disk
at once.

## Decision
`install_engine_with_room` asks `crate::room::with_room` for `ENGINE_TAKES` (200 MiB) before
`install_engine` starts; without that room the person is asked to download anyway.

## Consequences
A change to the size of Stockfish's official archive or program should revisit `ENGINE_TAKES`.
A nearly full disk can be warned about a download that would have fit.

## Where
- `crates/kchess-page-settings/src/engine.rs`: `ENGINE_TAKES`, `SettingsPage::install_engine_with_room`
