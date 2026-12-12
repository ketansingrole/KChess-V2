# 0694. The Windows executable carries its icon and version resources, written by number, and an 8 MiB main-thread stack

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Start menu and desktop shortcuts show the icon held in the executable's own resources, and
Windows reads the file's version from them too. A resource script written with `<winver.h>`'s
names (`VS_VERSION_INFO`, `VOS_NT_WINDOWS32`, `VFT_APP`) needs the Windows SDK's include path to
compile; their values are 1, `0x40004` and 1. A file version is four 16-bit numbers, while a
KChess version is a date (`2026.10.14`), possibly with a pre-release or build suffix.

MSVC links a main thread with a 1 MiB stack, where macOS and Linux give 8 MiB. The app walks
game trees, up to 1024 plies deep (`MAX_DEPTH`), recursively on its main thread.

## Decision
- On a Windows target, `windows_resources` writes `kchess.rc` with the numbers in place of the
  names, so no SDK include path is needed, and compiles it with `embed_resource`: the icon
  `apps/gpui/build/icon.ico`, the product name `PRODUCT`, `AUTHOR` as the company and
  `COPYRIGHT`. `four_part_version` turns the version into its leading numbers, padded with zeros
  to four (`2026.10.14` gives `2026,10,14,0`).
- `windows_stack` links every Windows binary with an 8 MiB main-thread stack: `/STACK:8388608`
  under MSVC, `-Wl,--stack,8388608` with the GNU toolchain.

## Consequences
A resource added to the script is written by its number, or the build needs the SDK headers.
A version part over 65535 or not a number ends the file version there. Lowering the stack, or
making the main thread's tree walks deeper, can overflow the stack on Windows alone.

## Where
- `apps/gpui/build.rs`: `windows_resources`, `four_part_version`, `windows_stack`, `PRODUCT`, `AUTHOR`, `COPYRIGHT`
- `apps/cli/build.rs`: `main`
- `crates/kchess-domain/src/tree.rs`: `MAX_DEPTH`
