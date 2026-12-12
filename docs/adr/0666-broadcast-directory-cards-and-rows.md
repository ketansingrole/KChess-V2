# 0666. The broadcast directory shows live and coming tournaments as cards with Lichess's covers, and finished ones as compact rows

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's broadcast covers are twice as wide as they are tall. The directory lists tournaments
live now, coming up and recently finished; the finished list is long, and a card with a full
cover for each would push everything else far down the page. A finished broadcast has no round
left to be alerted to.

## Decision
`WatchPage::broadcast_cards` lays live and coming broadcasts, and a search's results, out as
cards, as many to a row as fit the page's width inside its padding at `CARD_MIN` each, sharing
it; each card's cover is half as tall as the card is wide. `WatchPage::broadcast_rows` lays
finished broadcasts out as rows with a small cover (`THUMB_WIDTH` wide, half as tall), as many
to a line as fit at `ROW_MIN`, so a long list takes little room. `WatchPage::broadcast_card`
shows the alert bell only on a broadcast that is not finished.

## Consequences
A cover drawn at another ratio is cropped (`ObjectFit::Cover`). A change to the card or row
sizes must keep the 2:1 cover, and the finished list compact.

## Where
- `crates/kchess-page-watch/src/broadcasts/directory.rs`: `WatchPage::broadcast_cards`,
  `WatchPage::broadcast_rows`, `WatchPage::broadcast_card`
- `crates/kchess-page-watch/src/broadcasts.rs`: `CARD_MIN`, `ROW_MIN`, `THUMB_WIDTH`
