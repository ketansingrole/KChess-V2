# 0019. A packaged build ignores development overrides and test switches

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The development overrides (`Config::test`, and `KCHESS_ENGINE_PATH`, `KCHESS_VARIANT_ENGINE_PATH`, `KCHESS_VOICE_HELPER`, `KCHESS_SERVICE_BINARY`, `KCHESS_CORE_MODE`, `KCHESS_RUNTIME_DIR`, `KCHESS_UPDATE_FEED`, and programs `cargo xtask` built in `target`) can start other programs or point logins elsewhere. Software that can set the user's environment, or what a signed KChess is started with, must not be able to make it start its programs or send its logins elsewhere.

## Decision
`dev_overrides` is false when built with the `packaged` feature (`cargo xtask package`); `dev_override` and `Config::test_switches` return nothing then.

## Consequences
Every new override or test switch is read through `dev_override` or `Config::test_switches`.

## Where
- `crates/kchess-host/src/lib.rs`: `dev_overrides`
- `crates/kchess-host/src/config.rs`: `Config::test_switches`
- `tooling/xtask/src/package/mod.rs`: `compile`
