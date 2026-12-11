# 0286. An installation left in the Electron bridge's folder moves to KChess.app

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The 2026.10.18 release updated through an Electron bridge. ShipIt, Electron's macOS updater, names
the folder it installs into after the update's executable, which was the bridge's, so KChess was
left in `kchess-electron-bridge.app` and Spotlight found no KChess.

## Decision
A release build installed as a macOS bundle (`leave_bridge_folder`) checks at start whether its
bundle is the bridge's folder. If it is, and no `KChess.app` stands beside it, it renames the bundle
to `KChess.app`, reopens the app from there once this process has exited, and tells the caller to
exit before it starts anything. A `KChess.app` already beside it is never overwritten, and a rename
that fails leaves the app where it is.

## Consequences
The bridge's folder name is fixed by a past release and must not change. Debug builds never move
themselves.

## Where
- `crates/kchess-updater/src/install.rs`: `BRIDGE_FOLDER`, `leave_bridge_folder`, `leave_bridge`,
  `rename_bridge_folder`
