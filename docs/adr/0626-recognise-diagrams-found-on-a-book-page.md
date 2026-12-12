# 0626. A book page's diagrams are found as roughly square patches of ink, each then located as a picture of its own

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A book diagram's squares, frame and pieces join into one patch of ink, roughly square. Text and
coordinates make many small patches; a photograph or a figure is not checkered. A patch may take
in a coordinate or a number printed against the frame, so its bounds are not the board's edges.
A board can be drawn inside another's patch (a picture within a picture). The coordinates around
a board say which way up it is.

## Decision
- `find_boards` searches a page scaled down to `LONGEST_SEARCHED_SIDE` (1,600 pixels) on its
  longer side, where a board is still a hundred pixels or more.
- The paper is the brightness nine pixels in ten are no brighter than (`paper_brightness`); ink
  is `INK_BELOW_PAPER` (35) darker. Patches are the bounds of ink touching at sides or corners
  (`ink_patch_bounds`).
- A board's patch is at least `LEAST_BOARD_PART_OF_SHORTER_SIDE` (6%) of the page's shorter side,
  and no smaller than eight of the grid's least squares, and one side is at most
  `MOST_PATCH_SIDES_RATIO` (1.25) times the other. A patch inside another is the outer one's
  (`outermost`).
- Each patch, grown by `MARGIN_CHECKED_AROUND_PATCH` (8%), is located as a single picture
  (`locate`), which gives its squares' edges (`squares_located_alone`); a patch where no board is
  located is dropped.
- An `Area` is the board's squares alone, in the page picture's pixels, without frame,
  coordinates or caption. `Area::grown` adds a share of its size on every side within the
  picture, so a caller reading the board takes in its coordinates.
- Boards come in reading order (`reading_order`): a board whose middle is above the bottom of a
  row's first board is in that row, rows from the top, each from the left.

## Consequences
A diagram drawn in pale ink, smaller than 6% of the page, or joined to text so its patch is not
roughly square is not found. A change to a threshold is measured on book pages, as picture
reading is ([0070](0070-kchess-ui-reader-picture-reading-measured.md)).

## Where
- `crates/kchess-recognise/src/page.rs`: `find_boards`, `Area`, `Area::grown`,
  `squares_located_alone`, `outermost`, `paper_brightness`, `ink_patch_bounds`, `reading_order`
