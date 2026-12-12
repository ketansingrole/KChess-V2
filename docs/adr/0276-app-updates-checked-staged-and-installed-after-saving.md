# 0276. The app checks for updates itself, retries soon after a failed check, and installs a staged update only once every document is saved

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The GPUI app updates from the GitHub releases of KChess. What an update is, and fetching,
checking and installing one, belongs to `kchess_updater`; only the app knows its own version (the
workspace version that releases are tagged with, set by its build script as `KCHESS_VERSION`), the
release key it carries (`update-key.pub`, absent until `cargo xtask update-key` makes one) and the
player's update settings. Only an installed package updates: a development build reports updates
as manual unless `KCHESS_UPDATE_FEED` points it at another feed, which tests use to serve one
locally (packaged builds ignore that override, ADR 0019), and the Mac App Store updates its own
copy (ADR 0017).

A check at login often runs before the network is up; with only the six-hourly check, the next
try came six hours later.

Installing closes the app: the Windows installer replaces the running app, and on other systems
the package manager may wait for a password. An update whose install failed is still whole on
disk. When a later check found a newer version while an older one was staged, quitting used to
install the old one while the Settings page offered the new one.

A release's own notes cover only that release, so an update that skips releases would show only
part of what it brings.

## Decision
- The app checks on startup and every six hours (`CHECK_EVERY`) while automatic checks are on.
  After a failed check it checks again after one, five and fifteen minutes (`CHECK_AGAIN_AFTER`),
  one wait per failure in a row; after the last, the six-hourly check takes over. A successful
  check resets the count.
- The updater's log lines go to the app's log, connected before the first thing it does
  (`connect_log` in `leave_bridge_folder` and `init`). Version labels end in `CLIENT` so a report
  says which KChess app it came from.
- At startup, kept downloads of this version or older are pruned, but only while no installer
  holds the install lock (`InstallLock`); a new download prunes every kept download but its own.
- An update is installed on quit, or to restart into it, only after every document has reached
  the profile (`install` goes through the quit preparation; the on-quit install runs after quit).
  The Windows installer is started as the app quits, after the core closes (`restart`); other
  packages are applied off the UI thread.
- One install at a time: `install_saved` takes the staged update, so neither a second request nor
  quitting installs it again while one runs, and its kept folder stays held (`staged_hold`) from
  other copies' cleanup. If the install fails and the staged update still exists, it is put back
  and retrying installs it rather than downloading again (`retries_install`).
- When a check finds the same version as the staged one, the update is ready again
  (`Phase::Downloaded`); a newer version unstages the old one; up to date unstages it too, so a
  failed update is never installed on quit.
- Once an update is downloaded, the releases between this app and it are fetched once per update
  (`fetch_skipped`) so `notes` shows all they bring, newest first; a failure leaves the update's
  own notes.
- The update notice in the notification centre has the key `update`, so it is kept once per
  version: found again on the next start, it stays as it was, read or not.

## Consequences
A new path that installs an update must save documents first, take the staged update, and keep
its hold until the install ends. Changing the retry waits changes how soon an update is found
after login without network. A new notification for updates must keep the `update` key or it
will be shown again on every start.

## Where
- `apps/gpui/src/updates.rs`: `CHECK_EVERY`, `CHECK_AGAIN_AFTER`, `init`, `connect_log`,
  `Updates::check_again`, `Updates::found`, `Updates::install`, `Updates::install_saved`,
  `Updates::retries_install`, `Updates::fetch_skipped`, `Updates::notes`
- `apps/gpui/build.rs`
- `apps/gpui/update-key.pub`
- `crates/kchess-updater/src/lib.rs`
- `crates/kchess-ui-app/src/quit.rs`: `prepare_quit`, `after_quit`, `finish`
- `apps/gpui/src/updates/view.rs`: `ask_restart`, `primary_button`
