# 0207. A page action's id and a tab place's id are stored names, kept fixed

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Quick Pick remembers what was run: running a command pushes its id onto the `palette_recent`
view preference (`kchess:palette-recent`), which is saved with the player's preferences and read
back after a restart to list the recent entries. A page's actions (`ActionInfo::id`), every
board's Flip board (`ActionInfo::flip`) and the tabs Quick Pick lists as places
(`tab_places`, `{prefix}:{key}`) are found by that id.

## Decision
An `ActionInfo` id is a stored name, not a label: it is chosen once and not derived from text a
player reads. A tab place's id is its page's prefix and the tab's `WireKey`.

## Consequences
Renaming an action's id, a tab place's prefix or a tab's wire key drops it from every player's
recent entries. Change the label freely; keep the id.

## Where
- `crates/kchess-ui-nav/src/page.rs`: `ActionInfo`, `ActionInfo::flip`, `tab_places`
- `crates/kchess-contracts/src/types/view_preferences.rs`: `palette_recent`
- `apps/gpui/src/palette/view.rs`: `run`
- `crates/kchess-page-settings/src/toggles.rs`: `Quick` (`Quick::id` is a setting's stored id in
  Quick Pick's recent entries, kept fixed like an action's id)
