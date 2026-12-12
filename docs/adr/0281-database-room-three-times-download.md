# 0281. A download or import needs free disk space of three times its size

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A game database grows to about twice its download once its games are indexed: TCEC's 27 MB
download made a 57 MB database (measured 2026-11-25). Indexing needs further room while it runs.

## Decision
`grown` multiplies a download's or PGN file's size by `GROWTH` (3) before `with_room` asks
`crate::room::with_room` whether the disk has room; without it the person is asked to go ahead
anyway.

A player's games download has no size known before it starts; it still goes through `with_room`
with no size (`PlayerDialog::download`), so it asks for room as every other download does, though
a player's games are seldom large.

Every download that fills the profile's disk (the game databases, the puzzles, the speech model and
Stockfish) goes through `with_room`, which reads the profile's free space when the download is
asked for. Besides what the download takes, it keeps `KEEP_FREE` (2 GiB) free so the computer and
its other programs keep working; a download that would leave less asks the person first ("Download
anyway"). A disk whose free space cannot be read is not called full: the download goes ahead
without asking. Tests pin the free space with `PinnedFreeSpace`, whatever the disk running them
says.

## Consequences
A change to how databases are stored or indexed should measure the ratio again and adjust
`GROWTH`. Three times overestimates the final size, so a nearly full disk can be warned about a
download that would have fit.

An unreadable disk never blocks a download, so a full disk the system will not report is found only
when the download fails.

## Where
- `crates/kchess-ui-data/src/game_db.rs`: `GROWTH`, `grown`, `with_room`
- `crates/kchess-ui-data/src/room.rs`: `with_room`, `KEEP_FREE`, `short_of_room`, `PinnedFreeSpace`
- `crates/kchess-page-database/src/lib.rs`: `install_masters`, `install_tcec`
- `crates/kchess-page-database/src/player.rs`: `PlayerDialog::download`
