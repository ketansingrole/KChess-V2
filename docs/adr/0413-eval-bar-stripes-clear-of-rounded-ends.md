# 0413. The evaluation bar's waiting stripes stop short of its rounded ends

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Before there is a score or a result, the evaluation bar is drawn as light stripes over the dark
bar. The bar has rounded ends (`radii::SMALL`), and GPUI does not clip a painted path to a quad's
rounded corners, so a stripe drawn to the bar's top or bottom edge shows outside the rounding. A
bar can also be laid out shorter than its two rounded ends together, before it has room.

## Decision
`eval_bar` clamps every stripe point's height between the radius and the bar's height less the
radius, taking as the radius the smaller of `radii::SMALL` and half the bar's height, so a bar too
short for its ends has none to keep clear of. Once there is a score, White's share is a quad
rounded only at the bar's end, square where it meets the dark part.

## Consequences
A change to the stripes, the bar's radius or its painting must keep the stripes inside the rounded
ends, or clip them some other way, while GPUI does not clip paths to rounded corners.

## Where
- `crates/kchess-ui-board/src/engine_view.rs`: `eval_bar`
