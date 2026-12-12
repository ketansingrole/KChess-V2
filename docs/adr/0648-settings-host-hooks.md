# 0648. Settings reaches what only the app has through a `Host` global the app sets

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Settings shows things only the app crate holds: its updater, which replaces the app
(`apps/gpui/src/updates.rs`), its menu bar or tray icon (`apps/gpui/src/background.rs`), its
release's version, and the folder it is installed in, which Settings → Storage measures. The
Settings page crate cannot depend on the app, and its own tests run without one. Finding the
install folder reads the disk, so it must not run on the main thread.

## Decision
`Host` is a GPUI global of plain function pointers, each `None` where no app answers. The app sets
it as it starts (`cx.set_global(Host { … })` in `start_models`). Settings reads it through
`host`, which falls back to `Host::default()`, so without an app (this crate's tests) Settings
shows no updater and no icon, and reports its own crate's (the workspace's) version as the
release's (`version`). `install_path` hands back the function itself so Storage calls it off the
main thread. `Updater::card` draws Settings → Updates as the app's updater does, over About's
links; `Updater::can_check` says whether this installation updates itself, which shows its
switches. `Host::follow` returns the subscriptions through which Settings redraws when the
updater or the icon changes.

## Consequences
Anything Settings needs from the app is added as a field of `Host` and set in `start_models`; the
page must keep working, with that part hidden, when the field is `None`. The install-folder
lookup must stay a function Storage runs in the background, never a value read on the main
thread.

## Where
- `crates/kchess-page-settings/src/host.rs`: `Host`, `Updater`, `Follow`, `host`, `version`, `install_path`, `follow`
- `crates/kchess-page-settings/src/storage.rs`: `SettingsPage::refresh_free_space`
- `apps/gpui/src/main.rs`: `start_models`
