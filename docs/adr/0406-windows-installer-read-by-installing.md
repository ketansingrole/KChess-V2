# 0406. A Windows installer's files are read by installing it silently into a folder of its own

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Run silently into a folder of its own, an installer writes exactly what an installation holds.
NSIS takes the install folder from `/D=`, which must be
the last argument and unquoted. It does not take a path with `/` separators: `root()` joins
`target/package/…` with `/`, and an installer given such a folder installed somewhere else. An
installer that finds an installation recorded under `HKCU\Software\<GUID>` upgrades it in place,
as it should on a person's machine, and then ignores the `/D=` on its command line. Every
installer writes its own uninstaller.

## Decision
`installed_tree` empties a folder of its own under the work folder, forgets any recorded
installation, and runs the installer with `/S` and `/D=<folder>` last. The folder is rebuilt from
its components (`installed_folder`) so it is in the system's own separators. The files read from
it, less the uninstaller, are the installation's files; an installer that installed nothing is an
error.

`forget_installation` deletes the `HKCU\Software\<GUID>` key with `reg delete` before each run.
A key already absent counts as forgotten; one `reg` could not delete is refused, since the
installer would then upgrade the recorded installation instead of installing into the folder.
Only machines that make patches run installers: the Windows package job and the Windows upgrade
test, on disposable runners.

## Consequences
Running `cargo xtask deltas` on a Windows machine with a real KChess installation forgets that
installation's registry record. The work folder and the installed folder must keep the system's
separators, and `/D=` must stay the last argument.

## Where
- `tooling/xtask/src/deltas.rs`: `installed_folder`, `installed_tree`, `forget_installation`, `forgotten`
- `tooling/xtask/src/package/windows.rs`
- `.github/workflows/windows-upgrade.yml`
