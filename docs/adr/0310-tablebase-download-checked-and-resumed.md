# 0310. The offline tablebases download file by file, kept only when they match a pinned hash, and resume from the files on disk

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The offline endgame tablebases are the Syzygy tables of every position with up to five pieces,
downloaded once into the profile's `tablebases` folder (`tablebaseInstall`) so a tablebase lookup
of such a position needs no connection. The files come from Lichess's mirror of the tables, which
keeps the win/draw/loss tables (`.rtbw`) and the distance-to-zero tables (`.rtbz`) in folders of
their own (`3-4-5-wdl`, `3-4-5-dtz`). The download is large and may be stopped part way, by the
player, by a failure or by KChess closing, and the tables already on disk should keep answering
meanwhile.

## Decision
- `kchess_upstream::tablebases::FILES` pins each file's name, size and SHA-256 as the mirror
  lists them. `parse_files` refuses any line that is not a plain file name ending in `.rtbw` or
  `.rtbz`, a size and a SHA-256, so no listed name can reach outside the folder.
- Each file is written as `<name>.part`, checked against its size and SHA-256, then renamed. A
  file of the right size on disk was checked when it arrived, so a download fetches only the
  files missing (`Tablebases::present`) and a stopped download goes on from the files it has.
- One file failing lets the others finish, so the next download fetches only it; the first
  failure is the download's. A cancelled download ends each fetch at its next chunk.
- A stopped or failed download drops the fetches still running before their own cleanup, so
  `Tablebases::install` removes every `.part` file once the download is over
  (`Tablebases::remove_parts`).
- The `downloading` lock is held by the download running: a second `install` is refused rather
  than waiting, and `Tablebases::shutdown` cancels the `closing` token, which stops the download
  and starts no new one, then waits on the lock for the download to end before the profile is
  released. `install` reports its final status as not busy, since its guard lets go of `running`
  only as it returns.
- After a download or a delete the opened tables are dropped and opened again at the next probe;
  a missing folder opens as no tables yet.
- The wire types (`crates/kchess-contracts/src/types/tablebase.rs`) carry these meanings:
  `TablebaseProgress` is streamed to every window; its `received` is the bytes on disk so far, the
  files kept from an earlier download included, and `message` says why it failed.
  `TablebasePhase::is_terminal` marks the last report of a download (done, cancelled or failed):
  none follows it. `TablebaseStatus.installed` is true when every table is on disk;
  `files`/`total_files` and `bytes`/`total_bytes` are what is on disk against all there are;
  `pieces` is the most pieces the tables cover (`PIECES`, 5); `busy` is true while a download runs,
  whose progress arrives as events.

## Consequences
A file on disk at its listed size is trusted without hashing it again: anything else that writes
into the folder must go through `.part` and the check. A change to the mirror's layout or file
list changes `TableFile::url` or `FILES`. Closing KChess waits for the current chunk of every
running fetch.

## Where
- `crates/kchess-core-store/src/tablebase/mod.rs`: `TableFile::url`, `parse_files`, `Tablebases::install`, `Tablebases::download`, `Tablebases::fetch`, `Tablebases::write`, `Tablebases::remove_parts`, `Tablebases::shutdown`, `Tablebases::tables`
- `crates/kchess-upstream/src/tablebases.rs`: `FILES`
- `crates/kchess-upstream/src/tablebases.txt`
- `crates/kchess-contracts/src/types/tablebase.rs`: `TablebasePhase::is_terminal`,
  `TablebaseProgress`, `TablebaseStatus`
