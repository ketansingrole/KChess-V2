# 0607. The explorer's failure line offers the way out where the player is

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A lookup can fail because no Lichess account is connected, or for any other reason. The list
layout already has its own Look up button beside the Follow moves switch; the grid layout has no
such button.

## Decision
`PositionExplorer::render_failure` offers Connect Lichess in the explorer itself when the failure
is a missing account, rather than sending the player to Settings. Any other failure shows its
message; only the grid adds Try again, since the list's Look up button already does that.

## Consequences
Removing the list's Look up bar (`PositionExplorer::render_lookup_bar`) needs the list to show Try
again too. A new failure kind with its own recovery belongs in `render_failure`, beside the account.

## Where
- `crates/kchess-ui-explorer/src/draw.rs`: `PositionExplorer::render_failure`, `PositionExplorer::render_lookup_bar`
