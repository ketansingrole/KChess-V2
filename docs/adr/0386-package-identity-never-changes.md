# 0386. Every package installs as the identity every KChess installation updates through

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The updater (`crates/kchess-updater`) installs each kind of package over the installation that
is already there, and an operating system only treats a package as an upgrade when it names the
same app: the Mac bundle identifier, the Windows NSIS installation's GUID and the .deb package's
name. KChess's first installations were made by the Electron app, whose NSIS installer used the
GUID `6bb66f38-a1a5-5ec8-b24f-c899466885ca`. An Electron installation does not update straight to
a KChess package: it updates to a frozen stepping-stone release, whose manifests the release adds
(`tooling/xtask/src/electron_step.rs`).

## Decision
`Identity::new` gives every package the same fixed identity: the name `KChess` (the Mac app
`KChess.app`, the Windows product and install folder, the Linux folder `/opt/KChess`), the bundle
identifier `com.kchess.app`, the Electron app's NSIS GUID (`GUID`) and the .deb name `kchess`.
Each platform's fields are compiled only where that platform's packaging reads them.

## Consequences
None of these values may change: a package with a new identity installs beside the old one
instead of upgrading it, and installations stop updating. A new platform field is added to
`Identity` the same way, fixed for good once released.

## Where
- `tooling/xtask/src/package/mod.rs`: `Identity`, `Identity::new`, `NAME`, `GUID`
- `tooling/xtask/src/package/windows.rs`: `uninstaller`
- `tooling/xtask/src/electron_step.rs`
