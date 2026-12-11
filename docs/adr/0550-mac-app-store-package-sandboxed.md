# 0550. The Mac App Store package is the Developer ID app run in the App Sandbox, its programs only inheriting it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Mac App Store takes an installer package signed with a Mac Installer Distribution identity,
holding an app signed with an Apple Distribution identity and its Mac App Store provisioning
profile embedded. App Store Connect refuses a build in which any program is not sandboxed, and the
only entitlement the store allows on a program the app starts, beside
`com.apple.security.inherit`, is the App Sandbox itself. A library is loaded into a sandboxed
program and carries no entitlements of its own. App Review asks how each sandbox entitlement is
used (guideline 2.4.5), but not about the sandbox itself. KChess in the sandbox needs Lichess and
the downloads (network client), the Lichess sign-in's loopback listener (network server), voice
input (audio input and microphone), and the PGNs and exports a person picks (user-selected files,
read-write). Updates come only from the store, so the store's app needs no update manifest and no
Electron bridge.

## Decision
`package` builds the `.dmg`'s app with `assemble` (in store mode), signs it with
`app_entitlements`, and every nested program with `inherited_entitlements` (the sandbox and
`inherit`, nothing else); `.dylib`s are signed without entitlements. `app_entitlements` adds the
`application-identifier` (`<team>.<app id>`) and `team-identifier` the provisioning profile grants
only when there is a team. `verify` checks the deep strict signature and that the app and every
program in it carry `com.apple.security.app-sandbox`. Signing reads `KCHESS_MAS_APP_IDENTITY`,
`KCHESS_MAS_INSTALLER_IDENTITY`, `KCHESS_MAS_PROFILE` and `APPLE_TEAM_ID`, all or none: with none,
the bundle is signed ad hoc in the same sandbox, without an identifier, and copied to
apps/gpui/dist/mas to try locally, and no package is made. With all four, `productbuild` makes
`KChess-<version>-mac-arm64.pkg` and `pkgutil` checks its signature. The module is compiled on
every Unix for its tests.

## Consequences
An entitlement added to `app_entitlements` needs its explanation in
`app-store/sandbox-information.json` (copied into each version's App Sandbox Information, see
`docs/app-store.md`); `every_store_entitlement_is_explained_to_app_review` fails without one. A
program added to the bundle is signed with only the inherited sandbox; a capability it needs
belongs on the app. Setting only some of the signing variables is an error rather than a silent
ad hoc build.

## Where
- `tooling/xtask/src/package/mas.rs`: `app_entitlements`, `inherited_entitlements`, `signing`,
  `sign`, `verify`, `package`, `every_store_entitlement_is_explained_to_app_review`
- `app-store/sandbox-information.json`
- `docs/app-store.md`
