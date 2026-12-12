# 0642. The release tooling and the app read checksums, their signature and the release key through one parser, which accepts exactly `sha256sum`'s two line forms

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A release carries `SHA256SUMS.txt` in `sha256sum`'s format, its Ed25519 signature
`SHA256SUMS.txt.sig` (base64), and the app carries the release key's public half
(`update-key.pub`). The release tooling writes, signs and checks them; every installed app reads
them before it trusts a download. Until 2026-11-11 each end had its own reader: xtask read only
`<hex>  <name>`, the app any whitespace, a `*` and a trimmed name, so a line `sha256sum -b` writes
passed the app and failed xtask's check.

## Decision
`kchess_delta::sums` is the one reader and writer both ends use. A line is `sha256sum`'s: 64 hex
digits, a space, then a space (text) or `*` (binary), then the name; Windows line ends are
allowed, nothing looser (no tabs, no single space, no trailing whitespace). `line` writes the
text form. `listed` returns every digest listed for a name, lowercased; `digest_of` gives one
only when the name is listed exactly once. `parse_key` takes the key file's one line that is not
a `#` comment, the base64 of a 32-byte Ed25519 public key, and none when there is no such line
(no key has been made). `verify` reports a signature that is not base64 (`Unsigned::Unreadable`)
apart from one that is not the key's signature of these checksums (`Unsigned::NotTheKeys`).

## Consequences
A change to the accepted format changes it for the release check and every installed app at
once; a new reader of these files must go through `kchess_delta::sums`, not parse them again. A
name listed twice is never trusted.

## Where
- `crates/kchess-delta/src/sums.rs`: `FILE`, `SIGNATURE`, `line`, `listed`, `digest_of`,
  `parse_key`, `Unsigned`, `verify`, `the_checksums_read_as_sha256sum_writes_them`,
  `the_key_is_its_files_one_line_of_32_bytes`, `checksums_are_vouched_for_by_their_keys_signature_only`
- `tooling/xtask/src/sums.rs`: `file`
- `tooling/xtask/src/update_key.rs`
- `tooling/xtask/src/release.rs`: `verify_snap`
- `crates/kchess-updater/src/download.rs`: `download_signed`
- `crates/kchess-updater/src/lib.rs`: `sums_signed_by`
