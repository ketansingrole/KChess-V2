# 0047. Insights draws its headline figures and breakdowns in cards, as every page's content is

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Drawn bare on the page, the Insights headline figures and the breakdowns under them looked like another app's: every other page draws its content in a card.

## Decision
`headline` wraps the figures in `widgets::card`, and the breakdowns sit in cards under it.

## Consequences
A redesign of the page keeps its content in cards, matching the other pages.

## Where
- `crates/kchess-page-insights/src/draw.rs`: `headline`
