# 0218. KChess alerts inside the window while in front, by the system while away, and never about the board in view

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
macOS shows no banner for the app in front, so a system notification alone would go unseen while
the player is using KChess. An alert about the game on the board being looked at repeats what the
board already shows. Several KChess windows can share one profile and one core
(`docs/shared-core.md`); each would otherwise raise the same alert. The top right of every page
holds its tabs and menus, which a toast there would cover for as long as it shows.

## Decision
- `decide` alerts inside the window when KChess is in front and through the system when it is in
  the background, after the master switch, the kind's own switch and the front/background switch.
  A game alert whose game page is the page shown is dropped as `Outcome::Redundant`.
- A broadcast alert ignores the per-kind switches: the player asked for it by turning on that
  broadcast's bell. A test alert follows only the master switch.
- Only the KChess window that `alerts_here` names raises an alert.
- Toasts rise from the bottom right.
- Every alert goes through `announce` (the crates reach it through
  `kchess_ui_app::notifications::announce`) and is kept in the notification centre: as read when
  shown inside the window, as unread when shown by the system or held back only because KChess
  was away; not at all when redundant, switched off, or a test.
- The crates cannot reach the app, so the app names its alert path once with `set_announcer`, and
  `announce` calls it. Where no app has named one (a test of one crate), `announce` shows nothing,
  keeps the alert unread and answers `Outcome::Disabled`; `handle` likewise makes an empty
  notification list on first use where `init` has not run.

## Consequences
A new alert path must go through `announce` or it skips Settings, the shared-core check and the
notification centre. Moving toasts to the top right covers page controls.

## Where
- `apps/gpui/src/notifications/mod.rs`: `decide`, `kind_switched_on`, `alert`, `announce`,
  `kept_read`, `init`
- `crates/kchess-ui-app/src/core.rs`: `alerts_here`
- `crates/kchess-ui-app/src/notifications.rs`: `announce`, `set_announcer`, `handle`
- `crates/kchess-contracts/src/types/notifications.rs`: `NotificationInputFields` (`read` is true
  when the notification was seen as it arrived, inside the window, so it does not count as unread)
