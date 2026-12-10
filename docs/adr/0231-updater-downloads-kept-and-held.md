# 0231. Update downloads are kept per version between starts, and held while another KChess may clean up

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Each start used to clear the last one's download, so quitting before installing meant fetching
the whole package again. Several KChess apps (another profile, a development build) share the
downloads root. A newer download in one app removed a package another still offered, and
installing it failed; another app's cleanup also once removed a patch between its download and
the rebuild that reads it, so the rebuild failed and the whole package was downloaded instead.

## Decision
- Downloads are kept in a folder per version under `KEPT` in the downloads root (`kept_folder`).
  A package already downloaded and checked is used again; one cut short carries on from its
  `.part`. The macOS zip stays there after `unpack`, so a later start can unpack it again.
- One download of a version at a time: `download_signed` holds the folder's `.lock` for the
  download; another app downloading it waits, then uses the finished package.
- `hold_kept` takes a shared lock on the folder's `STAGED` file for as long as the `Downloaded`
  lives, taken before the download's own lock is let go, so no cleanup comes between the two.
  `while_held` keeps a patch's folder held while it is rebuilt. The bundle `fetch` unpacks on
  macOS is this app's own copy, so its download needs no hold.
- `prune_kept` removes stale versions' folders except those whose `.lock` or `STAGED` is held.
- Each running app has its own `Workspace` folder in the root, kept by a lock held while it runs.
  `Workspace::open` takes the root's `.lock` so that one app at a time clears stopped apps'
  folders (`clear_stopped`) and claims its own.
- `fetch_update` uses a release's patch when there is one for the installed version and it is
  the smaller download, and falls back to the whole package when the installed files are not the
  ones the patch starts from.

## Consequences
Anything that removes files under the downloads root must respect the `.lock` and `STAGED` locks.
A `Downloaded` must be kept alive for as long as its package is offered or read.

## Where
- `crates/kchess-updater/src/download.rs`: `KEPT`, `kept_folder`, `STAGED`, `Downloaded`,
  `hold_kept`, `prune_kept`, `download_signed`, `unpack`, `fetch`, `fetch_update`, `while_held`,
  `Workspace`
- `crates/kchess-updater/src/install.rs`: `clear_stopped`
- `crates/kchess-updater/src/tests.rs`: `old_kept_downloads_are_removed`,
  `each_running_app_keeps_its_own_downloads`
