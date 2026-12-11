# 0522. The Mac app is signed from the inside out, with only the microphone excepted from the hardened runtime

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
An app's signature seals everything in its bundle, so codesign must sign each nested program and
library before the app that holds them. codesign rejects files that are not code inside
`Contents/MacOS`, and the voice runtime carries its notices (`.txt`) beside its helper. The app
finds Stockfish, Fairy-Stockfish, the core service and the voice runtime beside itself
(`crates/kchess-client/src/layout.rs`). The command line works only where it can reach the core,
and a sandboxed (Mac App Store) app's core is out of its reach. A Developer ID app runs under the
hardened runtime, which needs an entitlement for each exception; KChess needs only the
microphone, for voice input. App Store Connect asks about export-compliance encryption for every
build unless the Info.plist answers it; KChess uses only exempt encryption (HTTPS).

## Decision
`assemble` puts the programs in `Contents/MacOS` and the voice runtime in `Contents/Resources`,
leaves the command line out of the store's app, and returns every program and library but the app
itself. `sign` signs those first, then the app: ad hoc when `KCHESS_SIGN_IDENTITY` is empty,
otherwise with the hardened runtime, a timestamp and `developer_id_entitlements`, which hold only
`com.apple.security.device.audio-input`. `notarize` submits the apps in one upload and staples
each, and does nothing for an ad hoc signature. `info_plist` adds
`ITSAppUsesNonExemptEncryption` false to the store's app only.

## Consequences
A new program or library in the bundle is added to the list `assemble` returns, or the app's
signature fails. Files that are not code stay out of `Contents/MacOS`. A feature that needs
another hardened-runtime exception adds its entitlement to `developer_id_entitlements`. Adding
encryption beyond HTTPS means changing the store's export-compliance answer.

## Where
- `tooling/xtask/src/package/mac.rs`: `assemble`, `sign`, `notarize`,
  `developer_id_entitlements`, `info_plist`
- `tooling/xtask/src/package/mod.rs`: `Built::programs`, `copy_voice`
- `tooling/xtask/src/package/mas.rs`
