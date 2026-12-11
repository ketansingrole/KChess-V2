# 0288. An update replaces only a packaged installation, never leaving no app to open

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The updater must know how the running app was installed, and replacing it can be interrupted at
any moment (a crash, a power cut, the person quitting). Each platform's package goes in
differently: a macOS bundle is a folder, an AppImage a single file, the Windows installer closes
the installation it runs over, and a .deb needs the package manager and a password.

## Decision
- Only a package counts as an installation (`detect`): a `.app` bundle on macOS; on Windows a folder
  the installer made, recognised by its `Uninstall *.exe` beside the app; on Linux the AppImage
  named by `$APPIMAGE`, which the AppImage runtime sets itself, or the .deb's folder under `/opt`.
  A build's `target` folder never counts.
- A macOS bundle (`replace`, `replace_by`) is first put whole beside the installed one, on its disk
  (`incoming`), then the two trade places in one step (`exchange`: `renamex_np` with
  `RENAME_SWAP`). Where the disk cannot exchange two paths, the installed app stays as it is and
  the person is asked to install by hand: moving it aside first, as earlier releases did (`aside`),
  would leave nothing where KChess opens from if the app stopped between the two moves.
- An AppImage (`swap_file`) is copied beside the installed one, made executable, and renamed over it.
- The Windows installer runs silently (`/S`) as an update (`--updated`, which keeps the shortcuts
  as they are), with `--force-run` to reopen the app (`installer_command`). It closes the
  installation it runs over, so it starts only once this app has saved and closed its core
  (`apply_on_quit`).
- A .deb on quit is installed by a shell helper (`DEB_HELPER`, `deb_helper`) that waits for this app
  to exit, runs `dpkg -i` through the elevation tool (which asks for a password), and records the
  exit status and the package manager's last words for the next start (`last_install_error`). The
  package is moved out of this app's download folder, which the next start may clear, beside the
  installation's lock. `pkexec`'s status 126, the person dismissing the password prompt, shows no
  error. A `failed` file, which helpers of earlier versions left without a cause, still reads as a
  failed update.
- Reopening (`reopen_after_exit`, `reopen_command`) waits for this process to exit, so two
  instances never run together, then opens the app: on macOS as a new instance with `open -n`, as
  Finder would; elsewhere by running it.
- What an interrupted install left beside the app (the old bundle at `aside`, a new copy at
  `incoming`, a .deb helper's package and half-written outcome) is removed on the next start
  (`tidy`).

What an installation puts on the disk (`installed_files`, measured by Settings → Storage through
`install_path`) is the package's path, except a .deb's, whose executable sits in `/opt/KChess`
with everything it installed, so its whole is that folder. A macOS update comes as the release's
.zip (`Package::MacZip`); the .dmg holds the same bundle.

## Consequences
Every step leaves a complete app where KChess opens from. The `aside` path and the `failed` file are
kept for what earlier releases left; they go once no installation can hold them. A disk without an
atomic exchange gets no automatic bundle update.

## Where
- `crates/kchess-updater/src/install.rs`: `detect`, `apply_with`, `installer_command`, `aside`,
  `incoming`, `replace`, `replace_by`, `exchange`, `swap_file`, `reopen_after_exit`,
  `reopen_command`, `deb_helper`, `DEB_HELPER`, `PKEXEC_PROMPT_DISMISSED`, `last_install_error`,
  `tidy`
- `crates/kchess-updater/src/tests.rs`: the replacement tests
- `crates/kchess-updater/src/lib.rs`: `Package`, `Install`, `installed_files`, `install_path`
