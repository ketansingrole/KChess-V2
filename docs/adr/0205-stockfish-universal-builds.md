# 0205. The downloaded Stockfish is the official universal build for the platform

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Official Stockfish releases offer several builds per platform tuned to CPU instruction sets; a
build for instructions the CPU lacks crashes. The universal builds dispatch at runtime to the
instructions the CPU supports. On macOS, release asset names have varied between releases
(`m1-apple-silicon`, `apple-silicon`, `arm64`, `x86-64`, `x64`), and the universal macOS binary
runs on both architectures.

## Decision
On Windows and Linux the install picks exactly `stockfish-<os>-<cpu>-universal.<zip|tar.gz>`. On
macOS it takes the first asset matching the CPU's names in preference order, then the macOS
universal build.

## Consequences
KChess gives up whatever a CPU-specific build would gain, in exchange for a download that
runs on every supported CPU. A release that renames its universal assets offers no download until
`pick_stockfish_asset` follows.

## Where
- `crates/kchess-core-engine/src/engine/managed.rs`: `pick_stockfish_asset`, `pick_mac_asset`
