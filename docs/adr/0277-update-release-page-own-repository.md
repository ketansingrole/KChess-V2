# 0277. An update's release page opens only on KChess's own repository

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The Settings page opens the update's release page for its notes or a manual download. The URL
comes from the update feed's answer, and the feed can be overridden in development builds
(`KCHESS_UPDATE_FEED`) or answer something unexpected.

## Decision
`Updates::release_page` opens the feed's `html_url` only when it starts with
`https://github.com/<REPOSITORY>/`; otherwise it opens the repository's releases list.

## Consequences
A page link taken from the feed must keep this check; widening it lets the feed send the player
to any site.

## Where
- `apps/gpui/src/updates.rs`: `Updates::release_page`
