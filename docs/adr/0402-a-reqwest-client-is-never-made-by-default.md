# 0402. A reqwest client is never made by `Default`; a source check refuses it

Status: Accepted, 2026-12-11.

## Context
[0025](0025-kchess-host-rustls-ring.md) builds every HTTP client through
`kchess_host::http::client`, which installs ring as the process's rustls provider first. Clippy
refuses the other ways to start one (`reqwest::get`, `Client::new`, `Client::builder`,
`ClientBuilder::new`), but it cannot name a trait's method on one type, so
`reqwest::Client::default()`, `ClientBuilder::default()` and a `#[derive(Default)]` over a client
field got through. Such a client panics in `build` unless something in the process installed the
provider before it: whether it works depends on what ran first.

The provider cannot install itself while it is ring. The workspace's rustls has exactly one
provider (ring), and rustls would take it as the process default on its own, but reqwest 0.13.5
never asks rustls for that: with `rustls-no-provider` it reads `CryptoProvider::get_default()`
and panics when nothing is installed, and its only built-in fallback is aws-lc-rs (its `rustls`
feature, the only other TLS choice it offers). Taking that would reverse 0025: aws-lc-rs is a
second cryptography library compiled from C beside the ring that update patches and the release
key already need, and with both, rustls has two providers and can no longer pick one itself, so
which library a client used would again depend on what ran first.

## Decision
`reqwest::Client` and `reqwest::ClientBuilder` are never made by `Default`. The boundaries test
`no_reqwest_client_is_made_by_default` reads every Rust file in `apps/`, `crates/` and `tooling/`
as syntax, tests included, and refuses `…Client::default` and `…ClientBuilder::default` (by
path, by `use` and its renames, by a renamed `reqwest`, and as `<reqwest::Client as Default>`)
and a derived `Default` on a type with a reqwest client in a field. Clippy keeps refusing the
other constructors, which it resolves by type.

`reqwest_finds_the_tls_provider_only_once_kchess_host_has_installed_it` shows the panic in a
process of its own. When it fails, reqwest has learnt to take rustls's own default: the check
and clippy's four entries can then go.

When the Lichess services cannot build their HTTP clients through the host's builder and
transport, `Services::new` fails with `COULD_NOT_START_A_CONNECTION` and the core does not open: a
client built without the host's builder lacks its TLS provider, and one without the host's
transport would send a simulation's requests to the network.

## Consequences
What a syntax check cannot see stays open: a bare `Default::default()` or `unwrap_or_default()`
whose type is inferred as a reqwest client. Every slot such a value lands in names the client
type, so it shows in review.

## Where
- `tooling/xtask/src/boundaries/tls_provider.rs`: `clients_made_by_default`
- `crates/kchess-host/tests/tls_provider.rs`: `reqwest_finds_the_tls_provider_only_once_kchess_host_has_installed_it`
- `crates/kchess-host/src/http.rs`: `client`
- `clippy.toml`: `disallowed-methods`
- `crates/kchess-core-lichess/src/lichess/services.rs`: `Services::new`
