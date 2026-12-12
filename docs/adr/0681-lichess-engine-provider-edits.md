# 0681. A Lichess engine provider's secret is saved before Lichess hears of it, and its state changes one at a time

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Engines registered on Lichess from this profile are served with one provider secret, made the
first time it is needed and kept sealed in the profile (0632). A registration call can be
cancelled after Lichess has made the engine, its answer lost; a secret made in memory only was
then made anew the next time, and the engine Lichess holds could no longer be served from here.

The saved serving state is read and changed by the person (register, rename, unregister, turn
serving on or off), by `resume_serving` when the profile opens, and by the core's shutdown.
Resuming once read the saved state while serving was being turned off and turned it on again
from what it had read. A shutdown that stopped a provider not yet started left resuming to start
it afterwards.

Lichess's update of an external engine takes the registration whole, provider secret included,
so renaming an engine also gives it this profile's secret.

## Decision
- `provider_secret` saves the sealed secret before any request reaches Lichess.
- Every change to the provider's state, `resume_serving` and the core's `shutdown` included, holds
  `provider_edits`. `resume_serving` checks `closed` after decrypting, under that lock, and starts
  nothing once the core is closing; `shutdown` sets `closed` before taking the lock to stop the
  provider.
- `rename_engine` adds the engine to this profile's engines and serves it from here afterwards.
- `unregister_engine` stops serving when no engine is left to serve.

## Consequences
A new path that changes the provider's state takes `provider_edits` first. The secret must never
be made without being saved first. Renaming an engine registered elsewhere moves its serving to
this computer.

## Where
- `crates/kchess-core/src/facade/lichess_engines.rs`: `provider_secret`, `resume_serving`,
  `rename_engine`, `unregister_engine`, `set_serving`
- `crates/kchess-core/src/facade.rs`: `shutdown`
- `crates/kchess-core/src/core.rs`: `provider_edits`
