# 0140. Insights groups games in first-seen order through a hash index

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Insights groups games by speed, opening family, ending, endgame material and pawn structure,
keeping the order in which each group was first seen. Finding a group by a linear scan made
grouping quadratic in the number of distinct groups: 20,000 distinct opening names took
hundreds of milliseconds.

## Decision
`Slots` keeps its entries in a `Vec` in first-seen order and indexes them by key in a
`HashMap`.

## Consequences
Grouping stays linear in the number of games. A change to `Slots` must keep both the
first-seen order, which the reports' sorts break ties by, and the hashed lookup.

## Where
- `crates/kchess-core-store/src/store/insights.rs`: `Slots`
