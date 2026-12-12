# 0567. The core's local connection admits this user alone, and a client refuses a pipe another user owns

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Clients reach the service over a Unix domain socket on macOS and Linux and a named pipe on
Windows. Other accounts on the same machine must not reach a user's core. Windows pipe names are
one namespace for the whole machine, so another account could create the pipe's name first and
pose as the core to collect the `hello` token. A Unix socket's peer can be identified; a Windows
pipe's server cannot cheaply learn its client's user, but the pipe's security descriptor can keep
other accounts from opening it at all.

## Decision
On Unix the socket is `0600` and `Listener::accept` reports whether the peer's user id is this
process's. On Windows every pipe instance is created with `OwnerOnly`: owner this user, and a
protected DACL with one entry granting this user all access (`O:<sid>D:P(A;;GA;;;<sid>)`); remote
clients are rejected, so `Listener::accept` reports every connection as this user's. `connect` on
Windows opens the pipe and refuses it unless `owned_by_this_user`, before sending anything. On
both, the token in `hello` is the check after the transport's (`docs/shared-core.md`, "Who may
connect").

## Consequences
Every pipe instance, the first and each one made for the next client, must carry the owner-only
descriptor; a client must check the pipe's owner before it writes. Dropping either reopens the
pipe to other accounts on the machine.

## Where
- `crates/kchess-client/src/transport.rs`: `Listener::bind`, `Listener::accept`, `connect`,
  `security::OwnerOnly`, `security::owned_by_this_user`
- `docs/shared-core.md`: "Who may connect"
