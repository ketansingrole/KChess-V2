# 0469. A Select is refilled as its source changes, never while drawing

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A gpui-kit Select told its items (`SelectState::set_items`) asks for its page to be drawn again.
Refilled from a page's render, it would ask for another frame on every frame. The account a
Studies page's Lichess tab shows follows the account playing online, and the accounts can change
at any time.

## Decision
Account pickers are refilled (`fill_account_select`) only when the accounts change: the Studies
page observes the accounts and calls `sync_lichess_account`, which keeps the tab's account while
it is still connected, otherwise takes the active one, refills the picker, drops the lists of
accounts that are gone and refills the Send targets (`sync_targets`). Nothing in a render calls
`set_items`.

## Consequences
A new picker or target list must be filled from an observer or an answer, not from a render, or
the page redraws without end.

## Where
- `crates/kchess-ui-app/src/accounts/picker.rs`: `fill_account_select`
- `crates/kchess-page-studies/src/lichess.rs`: `StudiesPage::sync_lichess_account`, `StudiesPage::sync_targets`
