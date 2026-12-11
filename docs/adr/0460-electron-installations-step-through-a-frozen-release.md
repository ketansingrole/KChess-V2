# 0460. Electron installations update through one frozen stepping-stone release

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Releases up to 2026.10.15 were an Electron app. Its updater (electron-updater 6.8, in every
Electron release) reads `latest-mac.yml`, `latest.yml` (Windows) or `latest-linux.yml` from the
newest published GitHub release, so every release must carry them, or Electron installations stop
updating. An Electron installation cannot install a KChess package straight away: the release
v2026.11.4 is the one whose installers take over the Electron profile at their first start (and
whose Mac zip carries the bridge for `com.kchess.electron`), after which KChess's own updater
brings the installation to the newest release.

electron-updater resolves each manifest `url` relative to the newest release's download folder
(`GitHubProvider.resolveFiles`), so `../<step tag>/<name>` resolves into the step's own release.
It checks the sha512 (base64, as it reads it) and size before installing; Squirrel.Mac and NSIS
then check the installer's signature. The Mac bridge finds the zip electron-updater kept by its
own name.

## Decision
`STEP` pins the stepping-stone release v2026.11.4: each installer's manifest, asset name, size,
SHA-256 (hex, as `SHA256SUMS.txt` lists it) and SHA-512 (base64, as electron-updater checks it).
`cargo xtask electron-step` writes the three manifests into every release with the new release's
`version`, so Electron sees an update, and the step's urls, sha512s and sizes, so Electron
downloads the step's original, signed bytes under their own names. Nothing is copied.
Before writing, `check_step` refuses a pin that is not one of the step's own installers (by
`kchess_delta::Asset::parse` against the step's version, never a name a later release or
`crates/kchess-updater` asks for, `KChess-<newest version>-…`), and `write` checks each
downloaded installer against its pins and the step's `SHA256SUMS.txt` against the release key.

## Consequences
`STEP` never changes: Electron installations of any earlier version depend on it, and the test
`the_step_is_frozen` fails on any change to its tag or files. The v2026.11.4 release's assets
must never be removed or replaced. Every release carries the three manifests, written by the
release job, and the release job fails when the step's assets no longer match their pins.

## Where
- `tooling/xtask/src/electron_step.rs`: `STEP`, `Pinned`, `Step`, `manifest_text`, `check_step`,
  `check_sums`, `write`
- `tooling/xtask/src/package/mac.rs`
- `.github/workflows/release.yml`
- `docs/releasing.md`
