# 0685. The account menu opens above its button, across the sidebar or centred on the rail, and lists accounts only when there are several

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The account menu's button sits in the sidebar's footer, beside Settings, so its menu has room
only above it. In the open sidebar the button is narrower than the sidebar, with Settings beside
it; on the rail it is an icon alone, without the account's name. With one account the button
already names it, so a list of accounts to play as would repeat it.

## Decision
- The menu opens above the button (`Anchor::BottomLeft`) and at least as wide as the sidebar's
  content (`SIDEBAR_WIDTH` less its two 16 px insets and 1 px edge, 33 px), so it reaches across
  the sidebar from the button's left edge. On the rail it is centred on the button
  (`Anchor::BottomCenter`) and at least 192 px wide.
- On the rail the button has the account's name as its tooltip, as the footer's other buttons do.
- With several accounts the menu lists them under Play as, then the account's pages, then logging
  out of this one or of all. With one it opens on the account's pages, and Log out names no
  account.

## Consequences
A change to the sidebar's insets or edge (ADR 0187) changes the menu's width with it, or the menu
stops short of the sidebar's edge or passes it. Moving the button out of the footer needs a new
anchor.

## Where
- `apps/gpui/src/account_menu.rs`: `menu_button`, `account_items`, `account_pages`
- `apps/gpui/src/shell.rs`: `SIDEBAR_WIDTH`
