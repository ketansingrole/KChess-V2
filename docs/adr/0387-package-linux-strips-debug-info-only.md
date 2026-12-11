# 0387. Linux packages drop only the debug info and keep the symbol table

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The release build of what KChess ships carries the debug info the standard library brings: 4 of
the command line's 27 MB on Linux. Stripping everything (`--strip-all`) also drops the symbol
table, and then a panic's backtrace in a player's log shows every frame as `<unknown>`. macOS
drops local symbols at link instead (`-Wl,-x` in `.cargo/config.toml`), because `strip` from
recent Xcode releases leaves dylibs that dyld refuses to load.

## Decision
On Linux, `compile` builds with `profile.release.strip="debuginfo"` (`LINUX_STRIP`): the debug
info goes and the symbols stay, so a backtrace still names its functions.

## Consequences
Linux packages are a little larger than a full strip would make them. A change to the release
profile's strip setting keeps the symbol table on Linux.

## Where
- `tooling/xtask/src/package/mod.rs`: `compile`, `LINUX_STRIP`
- `.cargo/config.toml`
