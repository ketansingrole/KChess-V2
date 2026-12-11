# 0442. Pieces are rasterized at the size they are shown, off the main thread, and their textures released

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Piece sets are SVGs. A piece rasterized once and scaled to the board blurs; rasterized at the
exact device-pixel size it is shown it stays sharp at any board size. A window being resized
asks for a new size every frame. GPUI keeps a drawn image's texture until it is released with
`App::drop_image` (see 0068), so before releases were added every size a resize passed through
stayed in the GPU atlas. The window being drawn is not among the app's windows until it has
been drawn, so a texture cannot be released with it there and then.

## Decision
- `piece_image` returns a piece of a set at `pixels` device pixels from the `PieceImages` global.
  A size not held yet is rasterized in the background by `rasterize_later`, the set's twelve
  pieces at once, and the asking view is notified when they are done; until then the piece's
  nearest held size stands in, scaled. A piece with no size held at all is rasterized at once.
- At most `MOST_PENDING` (two) sizes rasterize at once; a view asking while that many are
  pending is kept in `PieceImages::deferred`, notified when one finishes, and asks again.
- `PieceImages` keeps at most `MAX_IMAGES`: two piece sets at four sizes. `PieceImages::keep`
  drops the oldest and returns every image it pushed out or replaced; the caller passes them to
  `release`, which calls `drop_image` deferred (`cx.defer`) past the window being drawn.

## Consequences
Every caller of `PieceImages::keep` must release what it returns, or textures leak. During a
resize pieces are briefly a scaled neighbouring size. Raising `MOST_PENDING` lets a resize queue
rasterizations it will throw away.

## Where
- `crates/kchess-ui-board/src/board/looks.rs`: `piece_image`, `rasterize_later`, `PieceImages`, `PieceImages::keep`, `release`, `MAX_IMAGES`, `MOST_PENDING`
