# 0575. The release tooling writes and reads `.deb` packages itself, root-owned, with xz program files

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The Linux packaging writes a `.deb` (`tooling/xtask/src/package/linux.rs`), and the update
patches read an earlier release's `.deb` to find the files it installed
(`tooling/xtask/src/deltas.rs`). A `.deb` is an `ar` archive of `debian-binary`, the control
archive and the data archive, each a tar; dpkg installs the tar's entries with the ownership the
tar gives them. dpkg has read an xz data archive since 1.15.6, and xz makes the program files
about a quarter smaller than gzip. The control archive is a few hundred bytes. A `.deb` made by
another tool may hold symbolic links, and may compress its data archive as gzip, xz or not at all.

## Decision
One module, `tooling/xtask/src/deb.rs`, holds both directions, and is compiled on every platform
so its tests read back what the writer writes on every CI runner; only Linux packages with the
writer, so the writer's functions allow dead code elsewhere.

- Every tar entry is owned by root (uid and gid 0) with a zero mtime, folders first.
- The control archive is gzipped; the data archive is xz at preset 9, in 64 MiB blocks
  compressed on every core, as `xz -9 -T0` does.
- `ar` members are padded to an even length, as dpkg reads them.
- `read` accepts a `data.tar.gz`, `data.tar.xz` or plain `data.tar`, reads files and symbolic
  links, and skips folders: `Delta::rebuild` creates each file's parent folders. It returns the
  control archive by name, which the update patch carries as an extra (ADR 0278).

## Consequences
A data compression dpkg cannot read on the oldest supported system must not replace xz. A change
to the writer must keep the files root-owned. If the updater stopped creating parent folders,
`read` would have to record folders in the tree.

## Where
- `tooling/xtask/src/deb.rs`: `tarball`, `gzip`, `xz`, `ar`, `ar_members`, `read`, `AR_HEADER`
- `tooling/xtask/src/package/linux.rs`
- `tooling/xtask/src/deltas.rs`
- `crates/kchess-delta/src/lib.rs`: `Delta::rebuild`
