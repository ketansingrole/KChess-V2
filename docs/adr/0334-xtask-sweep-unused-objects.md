# 0334. On macOS the build sweep deletes every loose object file no program's debug map names

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
On macOS a debug build keeps each program's compiled objects (`*.rcgu.o`) beside it: its debug
info stays in them, and the program's debug map names them (`split-debuginfo = "unpacked"`,
Cargo's default there). An incremental build names them afresh every time and leaves the old ones
behind, so the folder they are written to only grows: `target/debug/deps` held 588,561 files
(47 GB) by 2026-11-10, and every build step slowed down with it. `check-fast` after a one-line
`kchess-core` edit took 213–246 s; with the 503,000 objects no program named deleted, 89–92 s.

Since Cargo 1.100 a program and its objects sit in its unit's own `out` folder
(`build/<package>/<hash>/out`); before, in `deps`. A build script run's `out` is the script's own
`OUT_DIR` and holds no objects of a program. A library's objects are never needed loose: programs
name them inside the library's `.rlib` (`….rlib(….o)` in the debug map).

## Decision
`check-fast`, `check`, `app` and `sweep` (`build_folder`) first sweep the units no current build
uses (`superseded`, ADR 0147), then on macOS the loose objects of every profile folder
(`object_folders`: each unit's `out` but a build script run's, and `deps`).

An object `<unit>.<…>.rcgu.o` belongs to the program `<unit>` or the library `lib<unit>.dylib`
beside it: `<crate>-<hash>` in `deps`, and in a unit's own `out` the same, or a program's bare
name (`kchess-cli`'s `kchess_cli`). It is deleted when that file is missing (its build is no longer
kept, or the objects are a library's) or when its debug map (the `N_OSO` symbols of a 64-bit
Mach-O file) does not name it. When the file is not a Mach-O file this reads, its objects are kept
(`Image::Kept`).

A program's objects change only when it is built again, so a program not built since the last
sweep (the time of `.kchess-swept`, `LAST_SWEEP_MARKER`, in the profile folder) keeps its objects
unread: a sweep after a rebuild reads a few programs, not hundreds.

Reading the debug map never trusts the file: a load command whose size is not a whole number
(at least one) of 8-byte words means the file is not a Mach-O file; a table is read only when the
file holds all of it (`read_at`), so a damaged table's size is never allocated; an object path is
read up to `LONGEST_OBJECT_PATH` bytes.

A profile folder is skipped while a build holds Cargo's lock on it (`build_lock`): its objects may
be about to be linked.

## Consequences
A change must keep every object a program's debug map names, keep the objects of a program it
cannot read, and leave a locked profile folder alone; otherwise a debug build loses its debug info
or a link fails. The marker means a program whose time goes backwards is not read again.

## Where
- `tooling/xtask/src/sweep.rs`: `build_folder`, `sweep_all`, `object_folders`, `sweep`,
  `LAST_SWEEP_MARKER`, `build_lock`, `Image`, `stale`, `debug_map`, `is_mach_o_command_size`,
  `read_at`, `LONGEST_OBJECT_PATH`
