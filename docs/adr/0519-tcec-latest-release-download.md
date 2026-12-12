# 0519. TCEC's engine games come as its latest GitHub release, fetched by tag, checked by GitHub's digest and replaced whole

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Top Chess Engine Championship publishes its games (`github.com/TCEC-Chess/tcecgames`,
CC BY-SA 3.0) as a GitHub release a season, each holding every game so far. The licence asks that
the games be shown with whose they are and on what terms. GitHub's API names the latest release
(`releases/latest`) with its tag, and gives each release file its SHA-256 as `sha256:` and the
digest; releases from before GitHub kept digests (2025) have none. The compact zip
(`TCEC-everything-compact.zip`) was some 27 MB in 2026, growing some 3 MB a season; besides the
standard-chess competitions (`TCEC-everything-compet-traditional.pgn`, 47 MB of PGN in 2026) it
holds the Chess960 and Double Chess960 competitions and the bonus and test games.

The compact release was some 27 MB to download (measured 2026-06); the Database page asks for that
much room before installing it and names the size on its action.

## Decision
- **Fetched by tag, never by link.** Only the tag is taken from GitHub's answer, and only when it
  is a plain name (`is_plain_name`: letters, digits, `-`, `_`, `.`, not starting with `.`, at most
  64 bytes), because the download URL is built from it as `{downloads}{tag}/{ASSET}`. Links the
  answer gives are never followed.
- **Checked, or not downloaded.** The zip's digest must be in the answer as 64 hex digits; it is
  kept lowercase for `fetch_file` to compare. A release without one is reported as not ready yet.
- **Standard chess only.** Only the standard competitions' file of the zip is read
  (`is_standard_competitions`).
- **One release at a time.** A newer release replaces the database's games
  (`import::Target::Replace`). The release the database holds is the file its import recorded
  (`recorded_file`, `{tag}/{ASSET}`), read back by `installed`, so the same release is never
  downloaded twice. After an import, the last position search's games (`Listed`) are forgotten,
  as they may be the database's old ones.
- **Bounds.** The zip may bring at most `MAX_ASSET` (512 MB, far above the 27 MB measured in
  2026); GitHub's answer at most `MAX_RELEASE` (1 MB) within `RELEASE_TIMEOUT` (60 s).
- **Attribution.** The database is made with `ATTRIBUTION` as its source line; `NAME` is only the
  first name listed, and the person may rename it.

## Consequences
Following a link from GitHub's answer, or accepting a tag with `/` or a leading `.`, would let the
answer send KChess anywhere. Dropping the digest requirement would read unchecked files. Changing
`recorded_file` or `ASSET` makes every installed database download its release again. Raising a
bound needs a new measurement. Any new import path must still forget `Listed`.

## Where
- `crates/kchess-core-gamedb/src/gamedb/tcec.rs`: `latest`, `is_plain_name`, `recorded_file`, `is_standard_competitions`, `STANDARD_COMPETITIONS_ENTRY`, `MAX_ASSET`, `MAX_RELEASE`, `RELEASE_TIMEOUT`, `ATTRIBUTION`, `NAME`, `GameDbService::tcec_install`
- `crates/kchess-core-gamedb/src/gamedb/master.rs`: `installed`, `fetch_file`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `Listed`
- `crates/kchess-upstream/src/sources.rs`: `TCEC_ASSET`
- `crates/kchess-page-database/src/lib.rs`: `TCEC_BYTES`, `TCEC_LABEL`, `install_tcec`
- `crates/kchess-core/tests/core/gamedb_tcec.rs`: the stand-in release (`compact_zip`,
  `Releases`) and the test that only the standard competitions' games are imported, the same
  release is not downloaded twice and a newer one replaces them
