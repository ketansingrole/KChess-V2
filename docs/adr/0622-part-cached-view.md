# 0622. A part of a view is drawn as a cached view of its own

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
GPUI redraws a view when it is notified and also when any view inside it is: a board sliding a
piece, or a clock ticking, redraws the page and the shell around it, and their whole trees are
built and laid out again. A cached view (`AnyView::cached`) is laid out alone in its slot, so a
panel sized for a flex row (`flex_1`, a minimum and a maximum width) takes its content's width
instead: long engine lines pushed the analysis panel past the window's edge.

## Decision
- A `Part` holds a slice of its owner's render (the shell's sidebar, a page's panel) and is
  embedded with `AnyView::cached`. It redraws when its owner is notified (the owner's own state
  changed), when a view inside it is, or when the windows refresh (settings); while the owner only
  redraws for a view beside it, the part's last frame, layout included, is reused.
- The owner draws its part with its own context, as its own `render` would, changing no state.
- `Part::panel` draws the part across the whole slot it is cached in, so a panel keeps the width
  its slot gives it.
- `Part::keyed` redraws on an owner's notification only when its `inputs` changed: everything
  `render` shows of the owner and of the models it reads. A notification that changes none of them
  (a model only the page shows, a redraw of the owner for another part) reuses the last frame.

## Consequences
A keyed part's `inputs` must cover every read of its `render` that is not a setting or the
window's size (those refresh the window), or the part shows a stale frame. A panel drawn as a part
uses `Part::panel`, not `Part::new`. Pages that use parts are listed in ADR 0185.

## Where
- `crates/kchess-ui-nav/src/part.rs`: `Part`, `Part::new`, `Part::panel`, `Part::keyed`, `Part::render`
- `apps/gpui/src/account_menu.rs`: `MenuInputs` (everything the account menu's button shows; part
  of the sidebar's keyed inputs, `SidebarInputs` in `apps/gpui/src/shell/sidebar.rs`, so the
  sidebar is drawn again when one of them changes)
