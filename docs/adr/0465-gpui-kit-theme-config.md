# 0465. KChess's colours reach GPUI Kit as a JSON theme of a few keys, with a darker dialog overlay

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
GPUI Kit reads its theme (`ThemeConfig`) from JSON, its colours keyed by name, and derives every
key it is not given from the ones it is. Its radii are read as whole pixels. Its own dialog
overlay, 5% black on light and 20% on dark, left a dialog hard to tell from a board or a list
under it. GPUI Kit's theme has no slot for some of KChess's colours: accented backgrounds, toned
and dimmed text, wins and losses.

## Decision
`kit_config` builds GPUI Kit's theme as JSON from a theme's resolved `--ui-*` colours: `KEYS`
names each kit key and the KChess colour it takes, and keys left out are left to the kit to
derive. Navigation shows its items muted and the current one in the primary colour
(`sidebar.foreground` is `--ui-text-muted`, `sidebar.accent.foreground` is `--ui-primary`).
The dialog overlay is `OVERLAY`, 35% black on light and 60% on dark. Every control and dialog is
rounded to `radii::BOX`, given as whole pixels. The colours the kit has no slot for go to the
`Palette` global.

## Consequences
A kit key that should not be derived is added to `KEYS`. A change to `OVERLAY` must keep a dialog
clearly apart from what lies under it in both modes. A radius that is not a whole number of pixels
would be rounded by the kit.

## Where
- `crates/kchess-ui/src/theme.rs`: `KEYS`, `OVERLAY`, `kit_config`, `Palette`
