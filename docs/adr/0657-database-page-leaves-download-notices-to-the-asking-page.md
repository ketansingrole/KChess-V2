# 0657. The Database page says nothing of a tournament or broadcast download: the page that asked does

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The game database emits one event per change (`GameDbEvent`), and every page that follows it
hears every event. A tournament's or a broadcast's games are downloaded at the Tournaments or
Watch page's request, and that page already tells the player how it went. The Database page
announces the other changes (a copy, a deletion with Undo, games put back, duplicates removed).

## Decision
`DatabasePage::follow_databases` ignores `GameDbEvent::TournamentDownloaded` and
`GameDbEvent::BroadcastDownloaded`; the Tournaments and Watch pages announce them.

## Consequences
A download is announced once, by the page the player asked from. A new download started from
another page announces itself there, or nobody says it finished.

## Where
- `crates/kchess-page-database/src/follow.rs`: `DatabasePage::follow_databases`
- `crates/kchess-page-tournaments/src/lib.rs`: `GameDbEvent::TournamentDownloaded`
- `crates/kchess-page-watch/src/page.rs`: `GameDbEvent::BroadcastDownloaded`
