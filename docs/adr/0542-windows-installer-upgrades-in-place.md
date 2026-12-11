# 0542. The Windows installer upgrades any earlier KChess installation in place, under the Electron app's names

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess's first Windows installations were made by the Electron app's per-user NSIS installer
(electron-builder). An installer, run by a person or by Electron's updater (with `--updated /S`),
must upgrade whatever installation is there rather than install beside it: the same GUID
(`Software\<guid>` and the per-user uninstall key, ADR 0386), the same folder
(`%LOCALAPPDATA%\Programs\KChess`, wherever the installation already is, or `/D=`), the same
`KChess.exe`, the same uninstaller name `Uninstall KChess.exe` and the same shortcuts. Releases up
to 2026.10.11 could also install for all users. The updater and the next installer both look for
the uninstaller by that name: the next installer runs it, and the updater leaves it out of the
installation's files (`tooling/xtask/src/deltas.rs`).

The update installer copies the files the updater rebuilt from a patch (`$EXEDIR\files`, ADR
0278); a copy that fails part way must not leave a half-written installation reported as done.

makensis reads its script as UTF-8 only with a byte order mark, and NSIS's `VIProductVersion`
takes only a numeric four-part version, where KChess's versions have three parts.

## Decision
`script` writes one NSIS script for both installers, differing only in `Payload`: `Inside`
compresses the staged folder into the installer people download; `Beside` copies the `files`
folder next to the update installer and aborts on any copy error, so the installation is written,
registered and given its uninstaller exactly as by the full one.

Before any new file is written (`REMOVE_EARLIER`), the earlier installation's own uninstaller
(Electron's or KChess's) is copied out and run in place with `/S /KEEP_APP_DATA --updated`,
keeping the user's data, as electron-builder's installer ran it; an all-users installation found
under HKLM is removed with its own uninstaller. The uninstaller (`UNINSTALL`) leaves shortcuts and
keys alone when run with `--updated`, since the new installer writes them at once. `ON_INIT` reads
the 64-bit registry view, where every earlier installer wrote its keys. `START_AGAIN` starts KChess
after a non-silent install or with `--force-run`, as the updater asks.

`package` writes the script with a leading `UTF8_BYTE_ORDER_MARK`, and `four_part_version` pads the
version with zeros for `VIProductVersion`.

## Consequences
`uninstaller` names the file every installer and the updater agree on, and may not change. The
all-users removal stays while installations from releases up to 2026.10.11 may still update.
The `files` folder of the update installer must match `stage_windows` in `crates/kchess-delta`.

## Where
- `tooling/xtask/src/package/windows.rs`: `Payload`, `update_installer`, `uninstaller`, `ON_INIT`,
  `UNINSTALL`, `REMOVE_EARLIER`, `START_AGAIN`, `script`, `four_part_version`,
  `UTF8_BYTE_ORDER_MARK`, `package`
- `tooling/xtask/src/deltas.rs`
