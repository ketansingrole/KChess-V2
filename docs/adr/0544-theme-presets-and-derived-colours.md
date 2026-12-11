# 0544. Theme presets are OpenChamber's palettes reduced to KChess's colours, and a palette's missing colours are mixed from its background, text and primary

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess's preset themes come from OpenChamber's built-in themes (MIT), which carry more colours
than KChess paints with and some with alpha. Their names and palettes belong to their original
authors. A user's own theme may give only `bg`, `text` and `primary`. Every frontend must show a
theme the same way, so the colours a palette resolves to cannot be worked out by each frontend.

## Decision
- `crates/kchess-domain/data/themes.json` holds the presets, in the order the picker lists them,
  reduced to the colours KChess uses, with translucent colours flattened over the theme's own
  background. Credits are kept in `THIRD_PARTY_NOTICES.md` and `apps/gpui/assets/ATTRIBUTION.md`.
- `kchess_domain::theme::colors` resolves a palette to every `--ui-*` colour in `NAMES`. A colour
  the palette gives is kept, written as `#rrggbb`; a missing one is mixed from `bg`, `text` and
  `primary` as CSS `color-mix(in srgb, a p%, b)` would mix them (`Rgb::mix`). It is `None` when
  `bg`, `text` or `primary` is missing or a colour is not `#rgb` or `#rrggbb`.
- `default_colors` is the default `kchess` theme, which has no palette: a graphite ramp warmed a
  touch toward the board's wood, with a moss accent.
- The GPUI app paints with these colours through `crates/kchess-ui/src/theme.rs`.

## Consequences
A preset added to `themes.json` keeps its credit and is flattened to opaque colours. A new
`--ui-*` colour is added to `NAMES` with a mix for palettes that leave it out, and to both
arrays in `default_colors`. Frontends read resolved colours; none mixes its own.

## Where
- `crates/kchess-domain/src/theme.rs`: `presets`, `Rgb`, `NAMES`, `Palette`, `colors`,
  `default_colors`
- `crates/kchess-domain/data/themes.json`
- `crates/kchess-domain/tests/corpus/theme.rs`
