# 0046. Insights refills its account choice only when the accounts or downloaded players change

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The page observes the game databases to offer downloaded players. The databases change with every import's progress, so the observer fires many times during one import.

## Decision
`sync_accounts` compares the sources with those offered and returns early when they are the same; the select is refilled only when a player is added or removed (or the accounts change).

## Consequences
The equality check must stay ahead of `set_items`, or the select is rebuilt on every import step.

## Where
- `crates/kchess-page-insights/src/page.rs`: `InsightsPage::sync_accounts`
