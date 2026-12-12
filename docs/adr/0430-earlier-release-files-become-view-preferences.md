# 0430. A setting an earlier release kept in its own profile file becomes its view preference, and the file goes only once the profile kept it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Earlier releases kept some settings (the interface zoom, where the window was left) in their own
files in the profile. A file still there was written by an earlier release after the preference
was saved (that release was opened on the profile again), so it is the newer value. The file was
once removed as soon as its value was set off to the core: a quit before the value arrived lost
both the file and the setting.

## Decision
`take_file` runs before the window opens. It reads the file, turns its text into a change with
the caller's `read` (`None` when the file is damaged) and sets it, so the file wins over the saved
preference. It then waits for every preference write so far (`Preferences::flushed`) and removes
the file only once they succeeded; if a write was refused the file stays and is taken again at
the next start. A missing file changes nothing; a damaged one is removed without changing
anything.

## Consequences
Taking the file costs a file read before the window opens (it is marked as a slow call). A file
whose value the profile cannot keep is read again at every start until it can.

Each file is removed off the main thread once the core has saved its value, so it can still be
there just after the value reads back; a test must wait for the removal rather than look at once (a
busy macOS runner still had `window-state.json`, 2026-11-27).

## Where
- `crates/kchess-ui-app/src/prefs.rs`: `take_file`, test `an_earlier_releases_file_becomes_the_preference_once`, test `an_earlier_releases_file_stays_until_its_value_is_saved`
- `crates/kchess-ui-nav/src/interface_zoom.rs`: `init`, `LEGACY_FILE`, `LegacyFile`, `Setting::from_legacy_file` (the file holds `{"zoom": …}`: a percent, or `"auto"` or anything else, which reads as Auto; `init` runs once, after the view preferences are read and before the window opens)
- `apps/gpui/src/window_state.rs`: `init`, `LEGACY_FILE`, `parse` (the file is the profile's `window-state.json`; `init` runs once, after the view preferences are read and before the window opens)
- `apps/gpui/src/e2e/settings.rs`: test `an_earlier_releases_window_and_interface_size_move_into_the_core`
