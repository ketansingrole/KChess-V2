# 0620. An icon's name is written as a whole string literal

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`cargo xtask icons` decides which SVG files the app ships by reading its sources: every
`icon("…")` call, and every string literal that is a name in its `ICONS` table. A name built at
run time is not seen, so its files would be missing or removed as unused.

## Decision
`icon` takes the name (`circle-dot`) of a drawing in the app's `icons/` assets. A table that keeps
an icon's name beside its label and hands it to `icon` later writes the name as a literal.

## Consequences
An icon's name is never assembled from pieces or read from data. A new name must also be listed
in `ICONS`.

## Where
- `crates/kchess-ui/src/lib.rs`: `icon`
- `tooling/xtask/src/icons.rs`: `ICONS`, `listed`, `wanted`
