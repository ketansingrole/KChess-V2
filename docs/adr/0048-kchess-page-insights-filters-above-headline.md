# 0048. Insights' filters keep their own line above the headline, shown only once there are games

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
With the filters beside the headline, they moved under it once the headline loaded wide, and back up when a filter matched nothing (and the headline went away), so a filter jumped from under the pointer that had just chosen it.

## Decision
`InsightsPage::render` stacks the filters in their own row above the headline (`v_flex`), and adds them only when there is an account or player to report on (`offered > 0`): filters wait for games to filter.

## Consequences
The filters' position must not depend on whether the headline is shown or how wide it is. It costs a line of height above the headline.

## Where
- `crates/kchess-page-insights/src/draw.rs`: `InsightsPage::render`
