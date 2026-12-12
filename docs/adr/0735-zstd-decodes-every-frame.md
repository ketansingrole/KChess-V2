# 0735. Zstandard streams are decoded over ruzstd, frame by frame, with checksums verified

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The puzzle download (`PuzzleService`) and game database imports are Zstandard streams. `ruzstd` is
pure Rust (no C library), but its streaming decoder reads one frame and leaves checksums to the
caller.

## Decision
`decode` reads every frame of the stream, skips each skippable frame (a 4-byte little-endian length
and that many bytes) and verifies each content checksum, as the reference decoder does. Lichess's
monthly files open with a skippable frame (0368, 0697). `ChannelReader` feeds it the download's
chunks as they arrive.

## Consequences
A stream of concatenated frames decodes whole. A stream that is not Zstandard, a truncated
skippable frame and a content checksum that does not match are `InvalidData` errors. Replacing
`ruzstd` must keep both behaviours.

## Where
- `crates/kchess-core-base/src/zst.rs`: `decode`, `ChannelReader`
