# 0041. Following keeps its list's order while you use it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The list puts who can be watched or challenged now first. Resorted on every presence poll, a friend starting a game swapped rows with the one under the pointer, Challenge and all.

## Decision
`order` is set from presence when the page opens, or when presence first comes; later presence shows in place. A player followed since goes after, by presence. Opening the page sorts it again.

## Consequences
Presence polls must not resort the list.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::order`
- `crates/kchess-page-friends/src/tests.rs`: `the_list_keeps_its_order_as_players_come_online`
