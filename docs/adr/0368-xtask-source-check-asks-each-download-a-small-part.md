# 0368. `cargo xtask source-check` asks each third-party download for a small part, weekly and never in `ci.yml`

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core downloads from third parties named in `crates/kchess-upstream/src/sources.rs`. A source
can go silent, move, or answer with something else (a parked or taken-over domain), and KChess
would only find out when a player's download fails. Downloading each file whole to check it is
too slow and too large (the Lichess archives and the puzzle database run to gigabytes), and a
check that runs on every pull request would turn it red for an outage upstream.

What the sources do, that the check relies on:
- Lichess refuses a request whose User-Agent names no program.
- Lichess publishes each month's archive in the first days of the next month.
- Lichess's `.pgn.zst` files open with a zstd skippable frame (the seek table a parallel
  compressor writes), whose first byte is any of 0x50 to 0x5F, not with a plain zstd frame.
- The Lichess puzzle database has been larger than 100 MiB since 2023.
- An archive index or a release listing is a few hundred KB at most.
- The Lichess account `thibault` and the Chess.com account `hikaru` always have games to read.
- GitHub's API allows a token a higher rate limit, which CI's shared runners need.
- curl's `--dump-header` with `--location` writes each redirect's headers before the final
  answer's.
- Community sources rot fast: one chess database's domain now serves a casino. That is why every
  third-party address the core reaches lives in `crates/kchess-upstream/src/sources.rs`, as plain
  data with its owner, and never as a literal elsewhere in the core.

## Decision
`cargo xtask source-check` asks each source only for a small part: an archive's `list.txt` and
`sha256sums.txt` and the first four bytes of its newest month, a GitHub release's listing, the
first bytes of a file with its size from `Content-Range`, or one player's latest game. The only
files fetched whole are the two smallest Syzygy tables (`KQvK.rtbw`, `KQvK.rtbz`), whose sizes
and digests the core pins in `crates/kchess-upstream/src/tablebases.txt`. The speech model, which
the core pins by SHA-256 in `crates/kchess-core-voice/src/voice/mod.rs`, is checked by its size
(`VOSK_MODEL_BYTES`) from a range request instead of being downloaded.

An archive counts as silent once its newest month is `SILENT_MONTHS` (3) months old. A zstd file
is accepted when it opens with either a zstd frame or a skippable frame. A size smaller than
`MIN_PUZZLE_BYTES` is not the puzzle database.

Every request goes through curl with a 60 s deadline on the whole request, 20 s on connecting, an
8 MiB cap on the answer, HTTPS only (redirects included), failure on an HTTP error and a
User-Agent naming the check. The status and size are read from the last answer in the dumped
headers. A GitHub token from `GH_TOKEN` or `GITHUB_TOKEN` is sent only to `api.github.com`, and
only through curl's standard input as a config line, never on its command line where other
processes could read it.

A failure names the source, its owner and its address. The weekly Sources workflow
(`.github/workflows/sources.yml`) runs the check; `ci.yml` never does.

- The sources fall into three lists, which `EVERY_SOURCE` joins: `DOWNLOADS`, each checked weekly
  by a part small enough to fetch; `SERVICES`, asked one question at a time, which a person sees
  fail where they ask, so they get no weekly fetch but each still names its owner; and
  `OTHER_ADDRESSES`, hosts the core reaches on the way to something else (GitHub's release
  downloads, Lichess's pictures and their older address).
- A `Source`'s `name` is what a failed check names; its `owner` is who runs it and where to look
  or ask when it changes.

## Consequences
A new download in `sources.rs` needs a check in `check_of`, which a test enforces, and every
third-party address in the core's shipped code must be a source, which another test enforces.
A pinned size, the accounts read, or the thresholds must change when the source changes, or the
weekly run fails. An outage upstream shows up as a failed weekly run, not on pull requests.

## Where
- `tooling/xtask/src/source_check.rs`: `check_of`
- `tooling/xtask/src/source_check.rs`: `archive`
- `tooling/xtask/src/source_check.rs`: `is_zstd`
- `tooling/xtask/src/source_check.rs`: `syzygy`
- `tooling/xtask/src/source_check.rs`: `vosk_model`
- `tooling/xtask/src/source_check.rs`: `curl_args`
- `tooling/xtask/src/source_check.rs`: `last_answer`
- `tooling/xtask/src/source_check.rs`: `github_token`
- `.github/workflows/sources.yml`
- `crates/kchess-upstream/src/sources.rs`
- `crates/kchess-upstream/src/sources.rs`: `DOWNLOADS`, `SERVICES`, `OTHER_ADDRESSES`
