# 0624. A panic is logged with its backtrace, and a run that ended without quitting is found by a marker no running app holds

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A crash should leave something in the log, as Zed keeps its panics and crash reports: a panic's
message, where it happened and its backtrace, and on the next start a line saying the last run
ended without quitting (a native crash, a force quit, power lost), naming macOS's crash report
(~/Library/Logs/DiagnosticReports, files whose names start with `KChess` and end in `.ips`).

- The core logs its own panics where it runs. With an embedded core, the core's panic hook
  already sees the app's panics; with the profile's service as the core, nothing in the app
  process logs them.
- A second app can be open on the same profile, so a marker file alone cannot tell a crashed run
  from a running one. The system releases a file lock when its process ends, however it ends.
- The system gives a quitting app limited time; a quit that outlasts it is killed.
- Windows removes no file that is open.

## Decision
- `report_panics` installs a panic hook once, only when the core is the profile's service
  (`open_profile`), that logs the panic and its backtrace and then calls the previous hook
  (stderr).
- Each running app creates `running-<session>` in the profile's logs folder and holds a lock on it
  for as long as it runs, writing its version in it. At start, `watch` reports each such marker
  it can lock (no running app holds it) as a run that did not quit cleanly, with the newest
  crash report written since that marker was, and removes it; a marker it cannot lock belongs
  to another running app and is left alone.
- `closed` removes this run's marker as the quit begins, not as it ends, so a quit that outlasts
  the system's time is not taken for a crash.
- `Marker::remove` closes the file before removing it.

## Consequences
The marker must stay locked for the whole run, so its `File` is kept open until the quit. A
change that removed the marker later in the quit would report killed slow quits as crashes. On
platforms other than macOS no crash report is named.

## Where
- `crates/kchess-ui-app/src/crashes.rs`: `report_panics`, `watch`, `closed`, `Marker`,
  `report_leftovers`, `system_crash_report_dir`, `newest_report`
- `apps/gpui/src/core.rs`: `open_profile`
- `crates/kchess-ui-app/src/quit.rs`: `quit`
