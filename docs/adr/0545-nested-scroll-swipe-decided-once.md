# 0545. A scroll area inside a scrolling page decides each swipe once, as it begins

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
GPUI hands a scroll event to every scroll area under the pointer, so a page that scrolls would
move along with a list scrolling inside it, and GPUI decides event by event which area moves.
macOS instead decides a swipe once, as it begins: a swipe that starts over the inner area scrolls
that area to its end and stops there, its momentum included; a swipe that starts with the area
already at its end that way, or elsewhere on the page, scrolls the page, and the area is left
alone as it passes under the pointer. A mouse wheel has no swipe: its notches go to the area until
it is at its end.

A trackpad's momentum events follow its lifted finger within a frame or two, so a gap of more
than 150 ms between two scroll events means a new stream. A stream whose start the area did not
see began elsewhere on the page when it comes from a trackpad (precise deltas), and is a wheel
otherwise.

## Decision
`nested_scroll` gives a page's inner scroll area this macOS behaviour. A `NestedScroll` keeps the
area's scroll handle and the owner of the current swipe between frames. Each event is decided by
`decide`:

- A `TouchPhase::Started` event makes the swipe `Undecided`; its first non-zero move makes it the
  area's if the area can move that way, the page's otherwise.
- An event more than `STREAM_GAP` (150 ms) after the last one starts a new stream: the page's for
  a trackpad, `Wheel` for a mouse wheel.
- The area keeps an event it owns (propagation stops, so the page does not move). For a swipe
  the page owns, GPUI has already moved the area too, so the area's own move by the delta is
  taken back. A wheel notch stays with the area while it can move, and passes on at its end.

Whether the area can move is read after GPUI has moved it: deltas are positive upwards, the offset
is 0 at the top and `-max` at the end, and the area could take the delta unless it was already at
its end that way before the move.

## Consequences
An area that owns a swipe keeps it to the end, momentum included, even past its end; the page
does not take over mid-swipe. Changing the 150 ms gap risks splitting one trackpad swipe from its
momentum (too short) or merging separate swipes (too long). The give-back relies on GPUI having
moved every area under the pointer before the handler runs.

## Where
- `crates/kchess-ui/src/widgets/scroll.rs`: `nested_scroll`, `NestedScroll`, `STREAM_GAP`, `decide`, `can_scroll_by`
