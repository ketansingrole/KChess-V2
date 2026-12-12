# 0632. A Lichess external engine's secrets stay in the core, and the engine host is reached through a trait with no login

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's external engine API (`/api/external-engine`) gives each registered engine a client
secret. Anyone who holds that secret can request analysis from the engine. A registration also
carries a provider secret. The computer that serves the engine waits for work with this secret,
and Lichess never shows it again. Lichess's engine host (`engine.lichess.ovh`) takes no login:
the secret in each request says who is asking. The engines that serve and use these requests
live in `kchess-core-engine`, which does not build the Lichess client.

## Decision
- `EngineRaw` reads the client secret, and `Registered` keeps it with the `LichessEngine`.
  The wire type `LichessEngine` has no secret, so frontends never get one.
- `Registration.provider_secret` is generated and kept by this computer.
- `EngineHost` sends every request to the engine host anonymously. It implements
  `ExternalEngineHost`, which `kchess-core-base` defines next to the protocol's shapes (`Work`,
  `Acquired`, `Analysed`), so the engines can reach the host without depending on the Lichess
  client.
- `EngineHost::acquire` answers `None` when Lichess ends the long poll with an empty body.

## Consequences
Neither secret may be added to a contract type or a log line. A new engine-host call goes
through `ExternalEngineHost` and adds no login. The protocol's shapes stay in
`kchess-core-base`, below both crates.

## Where
- `crates/kchess-core-lichess/src/lichess/external_engine.rs`: `EngineRaw`, `Registered`,
  `Registration`, `EngineHost`, `EngineHost::acquire`
- `crates/kchess-core-base/src/external_engine.rs`: `ExternalEngineHost`, `Work`, `Acquired`,
  `Analysed`
- `crates/kchess-contracts/src/types/engine.rs`: `LichessEngine`
- `crates/kchess-core/src/facade/lichess_engines.rs`: `provider_secret`
