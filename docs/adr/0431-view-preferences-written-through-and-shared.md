# 0431. The app shows its own view preference changes at once, saves them through one writer, and takes another app's changes unless it changed them since

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
View preferences (tabs, layouts, toggles) are kept by the core (`viewPreferences`), so a page
opens as it was left in any KChess app on the profile. Pages read them as fields
(`get(cx).watch_tab`) and change one at a time (`set(cx, ViewPreference::WatchTab(…))`, where
`None` forgets it and the page's default applies). Saves can be refused (a full disk). Before
this decision a refused write was dropped: the core never heard of it again and quitting reported
success. Another app's change stayed unseen until restart. Reads of the saved preferences can
cross with this app's own writes: a read begun before a change, or answered while a write of the
same preference is still on its way, holds an older value. A whole number in a float preference
(a clock turned 180°) arrived as `180.0` while the document kept `180`, so the same value was
written again and every other app re-read the preferences.

Before the window's place was a view preference, each app wrote its own `window-state.json` under
one shared temporary file name, so two apps saving at once lost one of the saves. Saving through
the core's single writer fixes this.

## Decision
- `set` changes the shown value at once and queues the write; writes are sent in order by one
  `Writer` off the UI thread (`Saving`). Setting the value already shown writes nothing, unless
  the core refused its latest write, in which case it is written again.
- `Saving` keeps the latest refused write of each preference, with why (`Preferences::failed`),
  until a later write of that preference succeeds. The quit flush sends the kept ones again and
  reports the first that is still refused. `Preferences::unsaved` marks a preference whose shown
  value is not what the profile keeps.
- On `profile:changed` for the view preferences (or a reconnect), `reload` reads them again; only
  the newest read is taken (`Preferences::reads`). `Preferences::adopt` takes each saved value
  except where this app changed the preference after the read began (`changes`, `changed_at`),
  has a write of it still unanswered (`Preferences::sending`), or holds a refused write of it.
- `used` is read as this start first read the preferences (`ViewPreferences::any_kept`), so what
  this start saves afterwards (an earlier release's files moved in, where the window was left)
  does not mark the profile as used before.
- A saved preference that cannot be read at startup starts from its default and is logged.
- The core's `set` turns whole numbers into integers (`integral`), as the document keeps them,
  before it compares, so an unchanged value writes nothing.

## Consequences
Every view preference change goes through `set`; a write elsewhere would bypass the ordering,
the retry and the local-change guard. A quit waits for every write so far and reports one still
refused. A reload never overwrites a newer local change or one still being saved, so two apps
changing the same preference at once keep their own until the next read after both settle.

## Where
- `crates/kchess-ui-app/src/prefs.rs`: `Preferences`, `Preferences::adopt`, `Saving`, `start`, `reload`, `set`, `used`, test `refused_writes_are_retried_at_quit_until_the_profile_keeps_them`, test `takes_another_apps_preferences_but_keeps_newer_local_changes`
- `crates/kchess-ui-app/src/writer.rs`: `Store`, `Writer`
- `crates/kchess-ui-app/src/quit.rs`: `on_quit`
- `crates/kchess-core-store/src/store/view_preferences.rs`: `set`, `integral`, test
  `an_unchanged_value_is_not_written_again`
- `apps/gpui/src/window_state.rs`: `track` (saves the window's bounds and mode through `prefs::set`)
- `apps/gpui/src/e2e/settings.rs`: test
  `an_earlier_releases_window_and_interface_size_move_into_the_core` (the window's place and
  interface size, once files each app wrote under one temporary name, are kept by the core)
- `crates/kchess-page-practice/src/lessons.rs`: `Lessons::new` (the course open is the
  `lesson_view` view preference; the page observes `Preferences` so a course chosen from Quick
  Pick or another window opens here too)
