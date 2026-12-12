# 0576. A two-finger swipe goes back or forward a page, decided by the trackpad's touch phases

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A horizontal two-finger swipe on the trackpad goes back or forward through the pages visited, as
a browser does, with an arrow at the edge that fills as the swipe nears the distance that commits
it. The same scroll events also carry ordinary vertical and diagonal scrolling, and the momentum
that follows a lifted finger. The trackpad reports when the fingers land and lift
(`TouchPhase::Started`, `Ended`, `Cancelled`), so the release is known rather than guessed from
pauses in the deltas.

## Decision
`Swipe` reads each scroll event's touch phase and travel. Travel is in the content's direction:
content moving right is positive `dx`, so fingers moving right go back. A `Direction` is back
(-1) or forward (1), and the pages, their history and the shell all share that sign.

- While pending, a firm vertical scroll (`VERTICAL_TRAVEL`, `DOMINANT_AXIS_RATIO` times the
  horizontal travel) claims the gesture for scrolling; horizontal travel past `LOCK_TRAVEL` that
  dominates the vertical by the same ratio engages the swipe; long travel
  (`DIAGONAL_SCROLL_TRAVEL`) that never turned horizontal is a diagonal scroll, not a swipe.
  A gesture claimed for scrolling is ignored until the fingers lift (`State::IgnoredUntilLift`).
- Travel past `THRESHOLD` arms the swipe when the page can go that way; falling back below
  `DISARM_RATIO` of it disarms it, so the swipe does not flicker at the line. Lifting the fingers
  while armed navigates (`Outcome::Go`).
- After the fingers lift, the state stays ignored until the next touch starts: momentum after
  the release is not part of the swipe.
- The page follows the fingers with growing resistance, at most `SHIFT_MAX`, or
  `BLOCKED_SHIFT_MAX` when there is no page that way. `Outcome::Feedback` carries the arrow's
  progress (0 to 1) and that shift; `Outcome::Clear` hides the arrow and settles the page.

`History` keeps the pages visited: leaving a page for another makes it one to go back to and
forgets the forward pages.

## Consequences
Only precise (trackpad) scroll events with touch phases drive the swipe; a mouse wheel never
does. A change to the travel constants changes how readily a scroll turns into a swipe. Code that
compares a `Direction` with zero relies on back being negative.

## Where
- `crates/kchess-ui-nav/src/swipe.rs`: `Swipe`, `State`, `Outcome`, `Direction`, `History`,
  `THRESHOLD`, `DISARM_RATIO`, `DIAGONAL_SCROLL_TRAVEL`
- `apps/gpui/src/shell.rs`: `scrolled`
- `crates/kchess-page-tournaments/src/timeline.rs`: `TournamentsPage::schedule_box`
