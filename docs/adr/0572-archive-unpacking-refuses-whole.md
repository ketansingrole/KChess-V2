# 0572. Downloaded archives unpack only regular files and folders, inside the target and a budget, or not at all

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess unpacks archives it downloads: managed Stockfish builds and the voice model. An archive
member can name a symbolic or hard link, a device or FIFO, an absolute path or a `..` path, any
of which would write outside the target folder or plant something other than a file. On Windows
a backslash is a path separator, and a colon names a drive or an NTFS alternate data stream
(`kchess.exe:hidden`), so a name that is harmless on Unix can escape or hide data there. An
archive can also expand far beyond its download size.

## Decision
Only regular files and folders are written, each strictly inside the target folder. A member
name is turned into a relative path by `safe_relative`: any backslash, and on Windows any colon,
is refused; `.` components are dropped; every other non-normal component (root, prefix, `..`)
is refused. Links (a tar link entry, or a zip entry whose Unix mode marks `S_IFLNK`), devices,
FIFOs and other entry kinds are refused. Every file's bytes are charged to one budget for the
whole archive; a file that would run past what remains stops the extraction. When a prefix is
given, a file outside it is refused, while a folder outside it is skipped. A cancellation token
stops the extraction at the next member. Any refusal fails the whole extraction rather than
skipping the member.

## Consequences
A change to the unpacking must keep every refusal fatal and keep `safe_relative` as the only way
a member name becomes a path; the voice model's prepared files also go through it. Callers own
the cleanup of a partly written target after a refusal, and choose the budget for what they
unpack.

## Where
- `crates/kchess-core-base/src/archive.rs`: `Unpack`, `Refusal`, `unpack_zip`, `unpack_tar`, `safe_relative`, `is_symlink_mode`, `write_member`
- `crates/kchess-core-engine/src/engine/managed.rs`: `extract`
- `crates/kchess-core-voice/src/voice/mod.rs`: `unpack_legacy`
