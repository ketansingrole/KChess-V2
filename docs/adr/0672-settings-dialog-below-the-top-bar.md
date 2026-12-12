# 0672. Settings is a dialog below the top bar, and its rounded corners are kept by what it holds

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Settings opens over the page it was opened from. The top bar's search finds settings, and its
window controls must stay in reach while the dialog is open. GPUI clips the dialog's contents
to a rectangle, not to its rounded corners, so whatever is drawn in a corner shows square over
the border; the page's pictures and labels were once drawn straight over the bottom corner. A
category asked for as the dialog opens (by the palette, or the one Settings remembered) may sit
out of a short window's sight, before the list of categories has been laid out.

## Decision
- `Workspace::settings_dialog` places its backdrop from `TOPBAR_HEIGHT` down, so the top bar
  stays usable; the close button, Escape or a press on the backdrop closes it, and a press inside
  the dialog stops there.
- The sidebar of categories fills the bottom start corner with its own rounding
  (`inner_corner`, the dialog's `radii::BOX` less its 1px border), and the page pane is padded by
  the same amount at its bottom, so it scrolls clear of the corner.
- `Sections::scroll_to` scrolls the list to the shown category's group through the scroll
  handle, which holds a scroll asked for before the list's first layout until that layout.

## Consequences
A change to the dialog's radius or border changes `inner_corner` with it (ADR 0464). Content
added to a corner of the dialog must round that corner itself.

## Where
- `apps/gpui/src/shell/settings_dialog.rs`: `Workspace::settings_dialog`,
  `Workspace::settings_dialog_body`, `inner_corner`, `Sections::scroll_to`
