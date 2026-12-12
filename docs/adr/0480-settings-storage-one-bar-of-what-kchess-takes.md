# 0480. Settings → Storage shows one bar of what KChess takes, never the disk

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Storage page gathers everything KChess keeps on this computer: the app and its service, every
download (game databases, puzzles, the speech model, Stockfish, the endgame tablebases) with its
Update or Delete, the files the Electron app left with Clean up, and whatever else the profile
holds, so nothing is left out. An earlier bar put the disk's free space at its end and drew a part
in a gray near the bar track's; people read that bar as their whole disk, and the gray part was
lost against the track.

## Decision
- One list of what KChess keeps, the largest first (a stable sort, so rows of one size keep their
  order), under the headline "KChess uses …" and one bar. The bar's segments are the rows, in the
  list's order, so the list is the bar's legend.
- The rows add up to the headline: `Measured::total` is the app plus every named row plus
  `Measured::other`, which is what the profile holds beyond the named rows (logs, themes, the
  databases' working files), never below zero and zero until the profile is measured.
- Each `Kind` keeps one colour in the bar and on its row's icon wherever its size puts it: a slot
  of the categorical palette, and for the profile's other files the palette's toned gray, which
  stands out from the track.
- Nothing beside the bar speaks of the disk. The free space appears only under Downloads, as
  what the disk has left for what can still be downloaded.
- A download in progress stays in the Downloads card until it is done, so a row never moves
  between the two lists while it runs.
- The accounts table (Settings → Storage) has one row per account with anything to report, the most
  data (downloaded plus stored) first. An account the player removed stays listed, badged Removed,
  while it still has stored or downloaded data or requests, so its past downloads are not hidden;
  requests tied to no account (signing in and the like) have their own row.

## Consequences
A new kind of stored file needs a `Kind` with its own colour and a field in `Measured::named`,
or it falls into "Logs and other files". Showing the free space in or beside the bar, or using a
gray near the track's, brings back the misreading. Moving a row on its first downloaded byte would
make it jump while the player watches it.

## Where
- `crates/kchess-page-settings/src/storage.rs`: `Measured`, `Kind::color`, `kept_list`,
  `usage_bar`, `largest_first`, `SettingsPage::storage_lists`, `SettingsPage::downloads_card`
- `apps/gpui/src/e2e/settings.rs`: test `storage_cleans_up_what_earlier_versions_left` (the bar's
  segments follow the list's order, largest first)
- `crates/kchess-page-settings/src/data.rs`: `data_rows`, `usage_table`, `SettingsPage::accounts_card`
