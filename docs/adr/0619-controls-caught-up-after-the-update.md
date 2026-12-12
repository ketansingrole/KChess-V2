# 0619. Controls that need the window are caught up once the update under way ends

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Some changes are learned without the window (a subscription, a task's answer, a handler given
only `cx`) but must be set in a control that needs it (an input's text, a Select's items).
`render` only reads, so it is never the place to catch such a control up. GPUI gives a view made
in the current update its window only through an effect queued after the current one.

## Decision
`with_window` runs its closure on the view with its window once the update under way ends
(`cx.defer`). When the window is not found yet, it defers once more, so a view made in this
update finds its window. Nothing runs once the view or its window is gone.

## Consequences
Code that must set a control from outside a window goes through `with_window` rather than doing
it in `render`. ADR 0031 is one use.

## Where
- `crates/kchess-ui/src/lib.rs`: `with_window`
- `crates/kchess-page-practice/src/repertoire/choices.rs`: `Repertoire::refresh_selects_soon`
  (the drill's study and chapter selects need the window, which a subscription does not bring;
  `stale_selects` makes one refresh for however many changes the update makes), and
  `Repertoire::follow_choices` (the trees and selects follow choices made elsewhere, Openings'
  Train or a study edited, when they change rather than when the page is next drawn)
