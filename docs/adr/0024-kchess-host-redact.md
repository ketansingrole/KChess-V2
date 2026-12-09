# 0024. Every log a user may hand over passes through redact, which keeps usernames

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Users hand over the app's diagnostics export, the shared service's `logs/service.log` and the command line's stderr; these must hold no secrets. Logs must still be matchable to an account.

## Decision
`redact` replaces the home folder, bearer tokens, Lichess tokens, credential fields and email addresses, and leaves usernames.

## Consequences
Any new log a user may hand over goes through `redact`; usernames are not redacted.

## Where
- `crates/kchess-host/src/redact.rs`: `module`
- `crates/kchess-host/src/redact.rs`: `secrets_never_reach_the_log`
