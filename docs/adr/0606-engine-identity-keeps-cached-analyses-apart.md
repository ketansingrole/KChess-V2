# 0606. An engine's identity keeps analyses cached by one engine from another's

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Analyses are cached in the profile under the identity of the engine that made them, so a change
of engine must change the identity, or one engine's lines would be shown as another's. Early
releases bundled Stockfish's WebAssembly build, whose identity was `stockfish-19-lite`; KChess
now ships the official native Stockfish beside the app. The bundled Fairy-Stockfish, which
analyses the variants Stockfish cannot play, is a different engine again.

Whether an engine is ready depends on whether it can be run. Unix has an execute permission,
which `access(2)` with `X_OK` checks; Windows has no such bit.

## Decision
- `BUNDLED_ENGINE_IDENTITY` is `stockfish-native`: fixed within a build, and different from the
  WebAssembly build's `stockfish-19-lite`, so caches written by early releases never mix with the
  native engine's.
- Any other engine, a configured one or the variant engine, is identified by `engine_identity`
  as its path, size and modification time. `variant_engine_status` reports Fairy-Stockfish as not
  bundled, so its identity is path-based and never that of the bundled Stockfish.
- `executable` checks `access(2)` with `X_OK` on Unix and only existence elsewhere;
  `is_executable_file` also requires a regular file.

## Consequences
Changing `BUNDLED_ENGINE_IDENTITY`, or marking the variant engine as bundled, mixes or discards
cached analyses. On Windows a file that exists is treated as runnable, so a configured path that
is not an engine fails only when it is started.

## Where
- `crates/kchess-core-engine/src/engine/status.rs`: `BUNDLED_ENGINE_IDENTITY`, `engine_identity`,
  `variant_engine_status`, `is_executable_file`, `executable`
- `crates/kchess-core/src/facade/engine.rs`: `EngineApi::engine_status` for `Core`
