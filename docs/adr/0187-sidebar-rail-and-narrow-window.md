# 0187. The sidebar collapses to a rail on the icons' column, and a narrow window opens it only for the moment

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The sidebar is 256 px open and a 64 px rail of icons closed. Its icons should not jump sideways
as it opens or closes. A window below 800 px wide has too little room for both the open sidebar
and a page. The interface size changes how wide the window is in the app's own pixels.

## Decision
- The rail is exactly as wide as the sidebar's padding either side, a navigation row's padding
  either side and its icon (`SIDEBAR_INSET`, `NAV_INSET`, `NAV_ICON`; 2 × 16 + 2 × 7 + 18 =
  `SIDEBAR_RAIL`), so an icon sits on the same column open or as the rail. On the right, the
  padding is less the sidebar's 1 px edge (`SIDEBAR_BORDER`), which takes room from the rows, so
  the rail's rows stay centred.
- Below `NARROW_WINDOW` the sidebar shows as its rail. Its toggle opens it there for the moment
  (`narrow_open`) without changing the kept choice wider windows show (`sidebar_open`). The window
  is measured again when its bounds or the interface size change (`fit_window`).
- The sidebar toggle's shortcut, menu item and command show or hide it at once, without the
  width's ease, since a command repeated many times a day should not wait on an animation. While
  the width eases, the sidebar is drawn in the shell rather than as its cached `Part`
  (`sidebar_toggled`).

On the rail a group's heading becomes a 16 px rule placed midway between the groups: the row above
ends 7 px below its icon and the sidebar's 4 px gap follows, so the rule keeps a 4 px margin below
it to the rows it heads (`NavBlock::render`).

## Consequences
A change to the rail's width, the padding or the icon size changes the others with it, or the
icons jump. A narrow window never overwrites the sidebar choice kept for wide ones.

## Where
- `apps/gpui/src/shell.rs`: `SIDEBAR_RAIL`, `SIDEBAR_INSET`, `SIDEBAR_BORDER`, `NAV_ICON`, `NAV_INSET`, `NARROW_WINDOW`, `toggle_sidebar`, `Workspace::follow_window`
- `apps/gpui/src/shell/sidebar.rs`: `Workspace::toggle_sidebar`, `Workspace::fit_window`, `Workspace::shown`
- `apps/gpui/src/shell/sidebar.rs`: `NavBlock::render`
