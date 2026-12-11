# 0563. A page opened after a wait leaves the keys where the person has put them since

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Some pages open only once an answer arrives that the person need not have waited for: the
analysis board opens a game once the board's saved session has been read. By then the person
may have given the keys elsewhere (opened Quick Pick again, clicked a field). Opening the page
took the keys, and so closed Quick Pick under the person's search.

## Decision
`keeping_keys_since` notes where the keys were when the thing was asked, runs the call that
opens the page, and, when the keys have moved since, gives them back to where they are now: the
page opens behind. A dialog that the call opened keeps the keys.

## Consequences
A page that opens after waiting on an answer goes through `keeping_keys_since` with the focus
read when the person asked, not when the answer came. The dialog check must stay, or a dialog the
page raises would open without the keys.

## Where
- `crates/kchess-ui-nav/src/shell.rs`: `keeping_keys_since`
- `crates/kchess-page-analysis/src/load.rs`: `when_read`
