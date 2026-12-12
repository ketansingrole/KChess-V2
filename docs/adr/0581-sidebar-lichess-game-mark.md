# 0581. The Lichess game's mark is a dot in a round halo beside Play, and a ringed dot on the rail icon's corner

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The sidebar marks Play on Lichess while it is your move (in a live game or a correspondence one)
or a live game is going on. Open, the row has room for a mark after its label. On the rail the
row is its icon alone, with no room beside it. A soft halo drawn as a box shadow's spread came
out square: GPUI's shadow spread ignores the element's rounded corners.

## Decision
- Open, the row ends in an 8 px dot, inside a 14 px round halo of the dot's soft tint on your
  move. The halo is the background of a round element, not a box shadow (`game_dot`).
- On the rail, the mark is a 12 px dot on the icon's top right corner, cut out of the icon by a
  2 px ring of the sidebar's own color. It is placed from the rail's measured layout: below the
  group's rule (1 px and its 4 px margin, so 5 px), 32 px down per row before it, and 3 px into
  the row, 18 px in from the group's start (`NavBlock::render`, element `sidebar-game-mark`).
- The mark is the primary color on your move, else muted (`game_color`).

## Consequences
A change to the rows' height, the rule's size or margin, or the icon's place moves the rail's
mark off the icon unless its offsets follow. A halo drawn as a shadow comes back square.

## Where
- `apps/gpui/src/shell/sidebar.rs`: `game_dot`, `game_color`, `game_mark`, `NavBlock::render`
