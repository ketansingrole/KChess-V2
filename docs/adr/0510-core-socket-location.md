# 0510. A profile's core is named by its plain canonical path, and its socket sits in a short private folder

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Clients and the service must agree on one socket per profile, however the profile's folder was
spelled. On Windows, `canonicalize` answers with a verbatim path (`\\?\D:\x`, `\\?\UNC\s\x`),
which takes `/` literally; every path in the profile derives from the canonical one, so the voice
helper's speech library, which joins `/am/final.mdl` onto the model folder, could not load the
voice model from the profile. The usual spelling is limited to 259 characters (`MAX_PATH`).

A Unix socket path is limited to about 104 bytes, and a long runtime directory can exceed it. The
App Sandbox (the Mac App Store's KChess) lets the app use only its own container: `/tmp` is
refused there, and the container's temporary folder already belongs to this user and app alone,
while its path is long enough that an extra folder could push the socket past the limit.

## Decision
`canonical` resolves the profile's real path, so two spellings of one folder share a core, and on
Windows turns a verbatim path back into its usual spelling (`plain_windows`) when it is one and
fits in 259 characters. On Unix, the socket is `core-<hash>.sock`, where the hash is of the
canonical profile path, in a `0700` folder `kchess-<uid>` that this user owns
(`private_dir`), under `$XDG_RUNTIME_DIR`, else `$TMPDIR`, else `/tmp`. When that path would reach
100 bytes the folder moves to `/tmp/kchess-<uid>`. In the App Sandbox the socket goes straight in
the container's temporary folder, with no extra folder and no `/tmp` fallback. On Windows the pipe
is named from a hash of the user name and the profile.

## Consequences
Every client and the service must name the profile through `canonical` before deriving its socket
or anything else in it. A change to the socket's location must keep it under the length limit and
inside the sandbox's container.

## Where
- `crates/kchess-client/src/discovery.rs`: `canonical`, `plain_windows`, `socket_path`,
  `socket_dir`, `private_dir`
- `crates/kchess-host/src/lib.rs`: `app_store`
