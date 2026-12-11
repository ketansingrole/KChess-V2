# 0364. `cargo xtask app --watch` restarts the app after a settled save, and a failed build leaves it running

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
GPUI views are compiled, so a change shows only after a rebuild and restart. A save often touches
many files at once. Windows refuses a build that replaces an executable a running app holds, but
lets it be renamed while it runs; until 2026-11-23 the watch stopped the app before building on
Windows, and a build that failed left no app at all. `cargo xtask app --stop` and quitting the app
both end its process, and the watch must tell them from a crash.

## Decision
- `watch` rebuilds once the sources have stayed unchanged for `SETTLED` after a save, and only
  restarts when the app's executable changed. A build that fails leaves the running app alone and
  the next save tries again.
- On Windows, `SetAside` renames the app's, the core service's and the speech helper's executables
  aside before the build (first removing one a previous build could not remove while it ran), puts
  back each one the build did not make anew, and removes the replaced ones only once the app that
  runs them has stopped.
- `Watch::stop_app` waits for the stopped app to end before the next starts, which also frees its
  window's place.
- `stop` removes the PID file before it stops the app, and `Watch::ended` ends the watch when the
  app exits successfully or the PID file is gone; any other exit waits for the next save.

## Consequences
On Windows, nothing may delete or overwrite the executables between `SetAside::new` and
`SetAside::put_back`. Reordering `stop` to terminate first would make a watch read `--stop` as a
crash and keep running.

## Where
- `tooling/xtask/src/app.rs`: `watch`, `Watch`, `SETTLED`
- `tooling/xtask/src/app.rs`: `SetAside`
- `tooling/xtask/src/app.rs`: `stop`
