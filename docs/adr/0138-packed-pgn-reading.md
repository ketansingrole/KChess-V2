# 0138. Packed PGN files are read as one stream of PGN text, with archive limits set by what 7-Zip, zip and bzip2 tools write

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
An import reads `.pgn`, `.pgn.zst`, `.pgn.bz2`, `.zip` and `.7z` files of any size, made by
whatever tool the person or the source used. Those tools leave traps the format does not show:
macOS's archiver adds a `__MACOSX/` folder and `._name.pgn` files holding another file's
attributes; a PGN file need not end with a blank line, so two files read back to back can join
their last and first games; parallel bzip2 compressors (`pbzip2`, `lbzip2`) write one bzip2
stream per block of text; `sevenz_rust2` has no encryption built in, so an encrypted archive
reports an unsupported method naming AES rather than asking for a password; a solid 7-Zip
archive is one compressed stream across all its files; and a 7-Zip dictionary can be as large
as 1.5 GiB, which an archive could ask for to exhaust memory. A damaged file can also stop
mid-game in a way that looks like a complete last game.

FICS packs its game archives as `.pgn.bz2` of one or more bzip2 streams.

## Decision
- A decoder thread (`start_decoder`) turns the packed file into one stream of PGN text that the
  import reads as it goes.
- From an archive, only the entries `archived_pgn` accepts are read (a `.pgn`, not under
  `__MACOSX/`, not named `._…`), unless the caller names others (`Source::only`); each is
  followed by a blank line so no game runs into the next file's first game.
- A `.pgn.bz2` is read with a multi-stream decoder (`MultiBzDecoder`), so every stream is read.
- A `.7z` decoder may use at most `SEVEN_ZIP_MEMORY_KB` (2 GiB, room for 7-Zip's largest
  dictionary); an archive asking for more is refused ("needs more memory than KChess allows").
  An unsupported method naming AES is reported as a password-protected archive. In a solid
  archive the other files are decoded and checked by the reader but never kept. The decoder runs
  on one thread, as the import reading the games is the slower side (not measured).
- The decoder's own failure fails the import even when the games read so far looked complete.

## Consequences
A change to the decoders must keep the blank line between entries, the multi-stream bzip2
reader, the memory limit and the AES-as-password mapping, or imports of real files break or a
hostile archive takes the computer's memory. Encrypted archives cannot be imported. A solid
7-Zip archive costs the decoding of files that are not imported.

## Where
- `crates/kchess-core-gamedb/src/gamedb/import.rs`: `archived_pgn`, `unzip_pgn`, `un7z_pgn`,
  `SEVEN_ZIP_MEMORY_KB`, `bunzip_pgn`, `start_decoder`, `read_into`, `Counted`
- `crates/kchess-contracts/src/check/gamedb.rs`: `PgnFilePath::packing`, `PgnPacking`
