# 0264. Settings edits are saved after a pause, one write at a time against what they were edited from, and Undo takes back a burst of changes to the same settings

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several windows can edit one profile's settings, a slider or a run of choices changes a setting
many times a second, and a save can fail or be answered after the person changed something else.
Writing the whole settings each time would write back what another window changed; showing the
core's copy as it arrives would drop edits not yet stored. On 2026-11-24 reading the custom
themes in `settings::init` kept the main thread waiting after the startup screen's Try again.
GPUI panics when an entity is updated again inside its own update.

## Decision
- **Startup.** The app's startup read (`check_later` in `apps/gpui/src/startup.rs`) reads the
  settings and the custom themes before the window's models start, so the window opens in the
  chosen theme; `init` reads nothing itself. Themes that could not be read leave only the
  built-in ones.
- **Saves wait and go one at a time.** An edit restarts a 400 ms pause (`SAVE_DELAY`), then is
  sent to a `Writer`, which writes saves in the order they were made. Each `Save` carries the
  settings shown and the base they were edited from, and the core writes only what differs.
  While a save is still writing, the next is based on it (`queued`), so a change undone during an
  earlier save is written too.
- **The core merges by key.** `save_desktop_settings`, under the settings write lock, copies each
  setting that differs between the sent settings and `base` onto the latest stored settings, so
  what another window changed in the meantime stays; a save without `base` writes the whole value.
- **A failed save is not retried on its own.** Its edits stay shown (`failed`, `dirty`); the next
  save is rebased onto the failed save's own base (`rebased`), so its edits are written with it.
  Quitting sends waiting and failed edits and reports why the last save failed (`flushed`).
- **Other windows' changes are adopted around local edits.** On `SettingsSaved` from the core or
  a reconnect, the settings and themes are read again, after this window's sent saves, and only
  the newest read is shown (`Reads`, ADR 0119). Settings this window has not edited take the
  stored copy (`adopt`); its own edits stay, still to be saved. The same applies when a save is
  answered after further edits, and a failed save reloads so what another window stored shows
  beside the unsaved edits. A read answered after a local change reads again from inside the
  update (`AppSettings::reload`) rather than through the entity, which would panic.
- **Undo.** Each change is numbered, so the notice of an older change cannot take back a newer
  one. Further changes to the same settings within 5 s (`EDIT_WINDOW`, about as long as the Undo
  notice shows) join the last change, so Undo goes back to before the first; a burst that ends
  where it started is a change of its own. Undo restores only the settings that still show what
  the change set: one changed since, here or in another window, stays (`restored`).
- **Taking an account's Lichess settings.** The preview lists what Lichess's preferences would
  change, but OK maps them again onto the settings as they stand then, not as they stood when the
  dialog opened: a setting changed while the dialog was open stays changed unless Lichess's
  differs. The change is an ordinary settings change, so its own notice offers Undo.

## Consequences
A change to saving must keep each save's base, or edits from other windows are overwritten. The
edit window is not tied to the notice's own display time: a change to either should check the
other. Callers that need the core to hold an edit before asking about it call `settings::flush`.

## Where
- `crates/kchess-ui-app/src/settings.rs`: `init`, `reload`, `AppSettings`, `AppSettings::reload`, `AppSettings::record`, `AppSettings::save_now`, `AppSettings::flushed`, `Saving`, `show_saves`, `rebased`, `adopt`, `restored`, `SAVE_DELAY`, `EDIT_WINDOW`
- `apps/gpui/src/startup.rs`: `check_later`
- `crates/kchess-page-settings/src/accounts.rs`: `use_lichess_settings`
- `crates/kchess-core/src/facade/settings.rs`: `save_desktop_settings`
