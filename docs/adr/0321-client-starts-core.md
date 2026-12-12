# 0321. A client starts the core detached, from this release's runtime copy except in the App Sandbox, within 30 seconds

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Starting the core copies it into this release's runtime folder and opens the profile. On a loaded
Windows PC, whose virus scanner reads the new executable first, that took over 5 s, and the app
said it could not open the profile while the core came up. In the Mac App Sandbox, a copy the app
wrote is quarantined and refused ("Operation not permitted" on start), and the App Store quits
KChess before it replaces the bundle. The core must outlive the window that started it. A core of
another release refuses a client with `sole` set when no other client used it, and is then
closing.

## Decision
`connect_or_start` reuses a running core, else starts this release's copy (`service_binary`
installs it from the bundled binary first), else in the App Sandbox (`kchess_host::app_store`)
runs the bundled binary itself. `launch` starts it detached (its own process group on Unix,
`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` on Windows) and waits for its `StartReport` line;
of two started at once, the second waits on `core.start.lock` and reports `alreadyRunning`.
`START_DEADLINE` (30 s) bounds the whole start: it is a bound, not a wait, since the client
connects the moment the core reports ready. A sole refusal for another release, or an
`alreadyRunning` with no core to connect to, waits for `profile.lock` (`released`) and starts
again. A core that does not answer `hello` within `HANDSHAKE_DEADLINE` fails the connection.

The service never runs from inside an app's folder: Windows cannot replace a running executable
during an update, an AppImage's files vanish when the app that started the core quits, and deleting
one app would pull the core out from under the other (`docs/shared-core.md`, "Where the service
runs from"). `install` copies the bundled binary into the runtime folder's `protocol::release()`
folder, reusing a copy whose digest matches and remaking one that differs. `install_into` writes
the copy under a temporary name (`.<name>-<pid>`), checks its digest and renames it into place, so
two apps copying at once never leave a broken file. `remove_other_releases` deletes every other
release's folder: on macOS and Linux a running service's file can be deleted and the service keeps
running; on Windows the delete fails and the folder stays until the next start.

## Consequences
Lowering `START_DEADLINE` brings back the false "could not open the profile" on slow Windows PCs.
The sandboxed build cannot run from a runtime copy, so its core runs from the bundle it shares with
the app.

The copy must stay a write-then-rename; writing the target in place lets a concurrent start run a
half-written binary. Cleaning up other releases must ignore failures, since on Windows a running
older core holds its folder.

## Where
- `crates/kchess-client/src/client.rs`: `START_DEADLINE`, `HANDSHAKE_DEADLINE`, `connect_or_start_within`, `released`, `service_binary`, `launch`, `the_sandbox_starts_the_service_from_the_bundle`
- `crates/kchess-client/src/runtime.rs`: `install`, `install_into`, `remove_other_releases`
- `docs/shared-core.md`
