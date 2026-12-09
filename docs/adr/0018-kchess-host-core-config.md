# 0018. The core's configuration lives in kchess-host, with host-agnostic field names

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A frontend configures the core without depending on it (`kchess-client`). A client that starts the shared service passes the configuration as JSON (`kchess-service serve --config`), without `data_dir`, which the profile names; earlier builds of this release wrote the same field names.

## Decision
`Config` is defined in `kchess-host`; its field names stay host-agnostic, each host mapping its own environment onto them, and the headless core knows none. `data_dir` is not serialised.

## Consequences
Renaming a field breaks configurations earlier builds wrote; new fields need serde defaults.

## Where
- `crates/kchess-host/src/config.rs`: `module`
- `crates/kchess-host/src/config.rs`: `Config`
- `crates/kchess-host/src/config.rs`: `the_config_crosses_as_json_without_its_profile`
