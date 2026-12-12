# 0663. The notification centre keeps each notification once by its key, and its panel opens over the page

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The notification centre keeps the notifications KChess showed so a missed one can be found again
(`notifications`, `recordNotification`). The same notification is often announced more than once:
a challenge seen again on each refresh, an available update checked again. Kept as new each time,
it would fill the history and come back unread. The centre is opened from anywhere, including
during a game, and a page of its own would take the player away from the board. Its types cross
the wire, so their meanings are a contract the core keeps:

- `NotificationEntry.at` is when it arrived, in milliseconds since 1970.
- `NotificationInputFields.read` is true when it was seen as it arrived (shown inside the window),
  so it does not count as unread (0218).
- A `NotificationLink` says where opening it leads: `Challenge` to the challenges on Play on
  Lichess, where it can still be answered while it stands; `Correspondence` to that game of one of
  the accounts; `LiveGame` to the real-time game on Play on Lichess; `ComputerGame` to the game
  against the computer; `BroadcastRound` to the round on Watch, at `game` when it is not empty;
  `Watch` to a Lichess game on Watch; `Update` to Settings › Updates; `None` nowhere.

## Decision
- A notification announced again carries the same `key`. Recording one whose key a kept one has
  replaces it, unless it says the same (`NotificationEntry::says`: the same title, body and link),
  which leaves the kept one as it was, read or not.
- The core keeps at most `MAX_ENTRIES` (100), none older than `RETENTION` (30 days).
- The centre is a bell at the end of the top bar, with a dot while something is unread, and a
  panel over the page: opening and closing it never leaves the page. Opening a notification goes
  where its link points and marks it read (`go`). A challenge no longer standing (answered,
  withdrawn or expired) shows as expired, and opening it shows the challenges as they stand now.
- The shortcut, the menu item and the tray item open the panel through the `MainWindowBell`
  global, which each bell sets as it is made (`toggle_panel`, `open_panel`). KChess opens a main
  window only when none is open (`open_main_window`, `in_window`), so the bell of the main window
  is the one in front.

## Consequences
A new kind of notification that can be announced again must give itself a stable key, or each
announcement is kept anew and unread. `says` ignores `read` and `key`, so a repeated announcement
never marks a read notification unread. A change of `at`'s unit breaks the panel's grouping by day
and its times.

## Where
- `crates/kchess-contracts/src/types/notifications.rs`: `NotificationLink`,
  `NotificationInputFields`, `NotificationEntry`, `NotificationEntry::says`
- `crates/kchess-core-store/src/store/notifications.rs`: `record`, `MAX_ENTRIES`, `RETENTION`
- `apps/gpui/src/notifications/centre.rs`: `Bell`, `MainWindowBell`, `toggle_panel`, `open_panel`,
  `expired`, `go`
- `apps/gpui/src/main.rs`: `open_main_window`
- `apps/gpui/src/background.rs`: `in_window`
