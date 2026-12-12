# 0727. The evaluation chart rounds its own corners

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
GPUI clips a canvas to a rectangle, so a canvas cannot show the rounded corners the rest of the
analysis page's boxes have.

## Decision
The evaluation chart paints its own background with the box corner radius and stops the current
move's line at the rounded edge when it lies within a corner's reach of a side.

## Consequences
Anything painted in the chart near its sides must follow the rounded outline, not the canvas
rectangle.

## Where
- `crates/kchess-page-analysis/src/review/chart.rs`: `paint_eval_chart`
