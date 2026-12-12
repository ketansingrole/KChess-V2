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

The Electron app's Linux packages were a .deb named `kchess`, with the app in `/opt/KChess`,
`/usr/bin/kchess` linked through update-alternatives, its desktop entry and icon, and a Snap named
`kchess` whose profile is `$SNAP_USER_DATA/.config/KChess`.

Installed apps ask a release for the package they were installed from by its name,
`KChess-<version>-<platform>-<arch><suffix>`, and for its update patch by
`<package stem>.from-<old version>.delta`; the packaging writes these names and the release
tooling reads them back (`Asset::parse`).

## Decision
`Identity::new` gives every package the same fixed identity: the name `KChess` (the Mac app
`KChess.app`, the Windows product and install folder, the Linux folder `/opt/KChess`), the bundle
identifier `com.kchess.app`, the Electron app's NSIS GUID (`GUID`) and the .deb name `kchess`.
Each platform's fields are compiled only where that platform's packaging reads them.

The .deb keeps the Electron .deb's layout (`deb`, its postinst and postrm) and declares
`Replaces`/`Conflicts: kchess-electron` (`control`), so installing it, or Electron's updater,
upgrades the Electron package in place and dpkg removes its files. The Snap keeps the Electron
Snap's name, plugs and confinement and the same profile folder (`snapcraft_yaml`), so the store's
update replaces the Electron Snap with this app and keeps everything.

## Consequences
None of these values may change: a package with a new identity installs beside the old one
instead of upgrading it, and installations stop updating. A new platform field is added to
`Identity` the same way, fixed for good once released.

The package names, like the identity, never change: a renamed package or platform or
architecture spelling is one installed apps can no longer find, and they stop updating.

The names an installation's files are installed under and found by never change either: the Mac
bundle `KChess.app`, the programs beside the app (`stockfish`, `fairy-stockfish`, `kchess-service`,
`kchess-cli`, each with the platform's executable suffix), the `voice` folder with its
`kchess-voice` helper, and the profile folder `KChess` in the platform's application data.
Installed apps update in place by these names, and the installed app finds its files by them.

## Where
- `tooling/xtask/src/package/mod.rs`: `Identity`, `Identity::new`, `NAME`, `GUID`
- `tooling/xtask/src/package/windows.rs`: `uninstaller`
- `tooling/xtask/src/package/linux.rs`: `control`, `deb`, `snapcraft_yaml`
- `tooling/xtask/src/electron_step.rs`
- `crates/kchess-delta/src/assets.rs`: `PREFIX`, `Asset::name`, `Asset::parse`, `Asset::patch`
- `crates/kchess-delta/src/tests.rs`: `every_package_keeps_the_name_installations_ask_for`
- `crates/kchess-delta/src/installed.rs`: `MAC_BUNDLE`, `STOCKFISH`, `FAIRY_STOCKFISH`,
  `SERVICE`, `CLI`, `VOICE`, `VOICE_HELPER`, `PROFILE`, `program`, `own_profile`
