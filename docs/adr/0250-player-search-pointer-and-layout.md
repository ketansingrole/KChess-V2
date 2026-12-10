# 0250. A player search's list is drawn deferred and picks on mouse down, and a name link stops its click

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The list under a player search field hangs below the field, over whatever the page lays out
after it, and the page clips its content: drawn in place, the list would be cut off at the
page's clip. The list is open only while the field has the keys, and a press on a row takes the
keys from the field first: the field blurs and the list closes on mouse down, before a click on
the row would land, so a click handler on a row never runs.

A player's name (`player_link`) is often drawn inside a row that is itself clickable, such as a
game or a standings row; a click on the name would otherwise also reach the row.

A Lichess username is at most 30 characters (`kchess_domain::links::is_username`), so a search
field wider than about 480px only adds empty space.

## Decision
- `name_list` wraps the list in `deferred(..)` with priority 1, so it paints over what follows
  the field and outside the page's clip.
- `name_row` picks a row on `on_mouse_down` with the left button, not `on_click`.
- `player_link` stops the click's propagation before it opens the player, so the name opens the
  player and not the row around it.
- `centred_search` gives the field a `max_w` of 480px (and a `min_w` of 240px).

## Consequences
Moving the list back into the normal layout brings back the clipping; moving a row's pick to
`on_click` makes rows impossible to pick with the pointer. Picking on mouse down means a press
that is dragged off the row still picks it. A clickable row holding a `player_link` cannot
also react to a click on the name. A change to the username length limit should revisit the
field's maximum width.

## Where
- `crates/kchess-ui-data/src/player_search.rs`: `name_list`, `name_row`, `player_link`, `centred_search`
- `crates/kchess-domain/src/links.rs`: `is_username`
