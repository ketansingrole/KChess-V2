# 0687. The release key is made once, its secret kept outside the repository, and a signature is checked against the committed key before it is written

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A release's packages and its `SHA256SUMS.txt` sit in the same GitHub release, so whoever can
replace a package can rewrite the checksums too. Every installed app trusts only checksums signed
by the Ed25519 key whose public half it carries (`apps/gpui/update-key.pub`), so a new key locks
every installed app out of updates, and a release signed with a secret that is not that key's is
refused by every app that downloads it.

## Decision
- `cargo xtask update-key <secret file>` makes the pair once: it refuses when
  `update-key.pub` already holds a key, and refuses a secret file inside the repository. The
  secret (base64 PKCS#8) is written owner-only and new, never over a file; the release job reads
  it from `KCHESS_UPDATE_SIGNING_KEY`.
- `cargo xtask sign-sums <file>` signs the checksums and checks the signature against the
  committed public key before it writes `SHA256SUMS.txt.sig`, so a wrong secret fails the release
  instead of every app's update, and nothing is written.
- Every release step that signs or checks needs the committed key (`require_public_key`), read
  through the parser the app uses (ADR 0642).

## Consequences
Replacing the key is a manual act, only when the secret is lost, and strands installed apps. A
change to signing must keep the check before the write.

## Where
- `tooling/xtask/src/update_key.rs`: `generate`, `sign`, `sign_with`, `require_public_key`,
  `the_checksums_are_signed_by_the_release_key_only`
- `docs/releasing.md`
