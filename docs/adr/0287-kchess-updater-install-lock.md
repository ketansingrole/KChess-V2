# 0287. One installer at a time holds an installation, until the install is done

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several KChess processes can run at once, and the install of an update often finishes after the
app has exited: the Windows installer, and the helper that runs the package manager for a .deb,
run on after it. Two installers into one installation, or a starting KChess tidying files an
installer is still using, would break it.

## Decision
`InstallLock` is a file lock in the downloads root, named from a digest of the installation's
canonical path with the `.install-` prefix (`INSTALLING`), beside the packages a helper installs
from. A process takes it (`InstallLock::take`) before installing, or says another KChess is
installing. It hands a clone to the installer or helper as its standard input
(`InstallLock::inherited`), so the lock is never free between this app exiting and the helper
taking over; the .deb helper keeps it on descriptor 9 until the package manager is done, the
outcome recorded and the package removed. This app never releases its own handle
(`hold_until_exit` in `apply_on_quit_in`): it is held until the process exits. `tidy` only removes
an interrupted install's leftovers when it can take the lock, and `clear_stopped` skips the
installations' locks and packages, removing only the folders of apps whose own lock is free.

## Consequences
Anything that runs on after the app to finish an install must inherit the lock. A lock file stays
in the downloads root per installation.

## Where
- `crates/kchess-updater/src/install.rs`: `InstallLock`, `INSTALLING`, `apply_on_quit_in`,
  `hold_until_exit`, `deb_helper`, `DEB_HELPER`, `clear_stopped`, `tidy`
