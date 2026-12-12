# 0579. What's new shows each release's notes once per profile, tracked by a forward-only view preference

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Each release's notes (`apps/gpui/WHATS_NEW.md`, built into the app) can be opened at any time
from the sidebar's account menu, Settings → Updates, Quick Pick or the menu. With an update they
should also be shown once, unasked: either before it installs, from its GitHub releases' text, or
on the first start after it. A profile can be shared by several installs, and an update's notes
read before installing would otherwise be shown again after the restart. A profile created before
the preference existed has no record of what it has read, and a brand new profile has nothing to
catch up on. A dialog opening at start would cover the board of a Lichess game in progress.

## Decision
The version whose notes were last shown is a view preference (`kchess:whats-new-seen`,
`WhatsNewSeen`), not a per-install setting. Restart and install in the pre-update dialog sets it
to the update's version; the first start after an update sets it to the running version. It only
moves forward: an install that fails after its notes were read leaves them read. At start, the
releases after the mark up to the running one are shown, newest first. With no mark, a profile in
use before (any view preference saved, `prefs::used`) gets the running release's notes alone and
a fresh profile gets nothing; a mark that does not parse as a version counts as an old profile's.
A start while a Lichess game is live shows nothing and leaves the mark, so the notes wait for a
later start. `updateShowNotes` turns both unasked dialogs off, and the box in either dialog is
that setting.

A release reads as its summary, then its items under Added, Changed and Fixed, each with its
group's icon; a release from before the groups lists its titled items as published. The dialog is
as wide as the window less its margins, within `DialogSize::Large`, so most notes take a line or
two; a short window scrolls the notes rather than cut them off.

Settings → Updates always shows the `update-show-notes` switch, even where the updater's own
switches (auto check, auto download, install on quit) are hidden because this installation cannot
check for updates: every installation shows what an update brought, however it was updated.

## Consequences
The mark must never move backwards, or read notes reappear. Anything that opens the notes
unasked must check `updateShowNotes` and a live Lichess game, and record the mark as it shows
them.

## Where
- `apps/gpui/src/whats_new.rs`: `to_show`, `on_start`, `open_before_update`, `open_after_update`, `room`
- `apps/gpui/src/updates/view.rs`
- `crates/kchess-ui-app/src/prefs.rs`: `used`
- `crates/kchess-contracts/src/types/view_preferences.rs`: `WhatsNewSeen`
- `crates/kchess-page-settings/src/updates.rs`: `SettingsPage::updates`
