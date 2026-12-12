# 0497. A profile's Lichess tokens are sealed with AES-256-GCM under a key the OS credential store keeps, named after the profile

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every KChess app that opens a profile must open the same tokens, and a token must not be readable
from the profile's files alone. The OS credential store (Keychain on macOS, Credential Manager on
Windows, Secret Service on Linux) can be locked, can deny access, or can drop a write silently. Its
errors can carry platform detail. Two profiles on one machine, or a copied profile, must not share
a key. Automated runs must never touch the user's credential store. The profile id file was once
rewritten in place: a crash between emptying it and writing it left the id empty and every saved
login unreadable.

## Decision
`Credentials` seals a token with AES-256-GCM under a 32-byte random key: the text is `kcs1:`
(`SEALED`) followed by base64 of a 12-byte nonce and the ciphertext with its tag. A login without
`kcs1:` was sealed by a host (tests, `--no-credentials`), which opens it (`Capabilities::decrypt`).
The key is kept in the OS store under the service `KChess` (`SERVICE`) and the account
`credentials-<id>`, where the id is 16 random bytes in hex in the profile's `credentials.id`
(`ID_FILE`), written with `write_private` so it is replaced whole. Under the test switches the key
is the profile file `credentials.test-key` (`FileKeys`) instead.

`KeyStore::available` never prompts. `KeyStore::read` answers `None` only when the store says there
is no key; a locked, denied or failing store is an error, because replacing the key then would make
every saved token unreadable. Opening never creates a key; sealing creates one on first use, then
reads it back and fails the login when the store did not keep it. A store error is reported by kind
only, never with the platform's detail.

OS credential stores block and may prompt, so `Capabilities` runs every `Credentials` call
(`available`, `seal`, `open`, `forget`) on a blocking thread (`blocking`), off the core's worker
threads. With the profile's credentials, a login without `kcs1:` (such as one the Electron app
sealed with `safeStorage`, prefix `v10`) is not sent to a host, which could not open it since the
Electron takeover was removed: `Capabilities::decrypt` refuses it and asks to reconnect the
account, while the profile's own logins still open. Without the profile's credentials, a `kcs1:`
login is refused as saved by another KChess rather than sent to the host.

## Consequences
The service name, the account format, the id file and the `kcs1:` prefix are on users' machines:
changing one makes every saved login unreadable. A new `KeyStore` must keep "no key" apart from
"could not read".

## Where
- `crates/kchess-core-base/src/secrets.rs`: `Credentials`, `KeyStore`, `SystemKeys`, `FileKeys`, `SEALED`, `SERVICE`, `ID_FILE`, `TEST_KEY_FILE`, `write_private`
- `crates/kchess-core-base/src/capabilities.rs`: `Capabilities::decrypt`
- `crates/kchess-core/src/core.rs`: `Credentials::for_profile`
- `crates/kchess-core-base/src/capabilities.rs`: `Capabilities::decrypt`, `blocking`
