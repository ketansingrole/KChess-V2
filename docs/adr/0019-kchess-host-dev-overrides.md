# 0019. A packaged build ignores development overrides and test switches

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The development overrides (`Config::test`, and `KCHESS_ENGINE_PATH`, `KCHESS_VARIANT_ENGINE_PATH`, `KCHESS_VOICE_HELPER`, `KCHESS_SERVICE_BINARY`, `KCHESS_CORE_MODE`, `KCHESS_RUNTIME_DIR`, `KCHESS_UPDATE_FEED`, and programs `cargo xtask` built in `target`) can start other programs or point logins elsewhere. Software that can set the user's environment, or what a signed KChess is started with, must not be able to make it start its programs or send its logins elsewhere.

On 2026-11-11 a packaged app honoured `KCHESS_CORE_MODE`, a development switch; and a packaged
build without Fairy-Stockfish or the voice helper beside it looked for them in the build
machine's `target` folder, at a fixed path on the user's disk.

## Decision
`dev_overrides` is false when built with the `packaged` feature (`cargo xtask package`); `dev_override` and `Config::test_switches` return nothing then.

`kchess_client::Layout` reads every override through `Layout::dev_path`, and looks in this
repository's build folder only through `Layout::built`; both answer nothing unless the layout's
`dev` is set from `kchess_host::dev_overrides`.

## Consequences
Every new override or test switch is read through `dev_override` or `Config::test_switches`.

## Where
- `crates/kchess-host/src/lib.rs`: `dev_overrides`
- `crates/kchess-host/src/config.rs`: `Config::test_switches`
- `tooling/xtask/src/package/mod.rs`: `compile`
- `crates/kchess-client/src/layout.rs`: `Layout::dev_path`, `Layout::built`, `Layout::mode`, the
  tests `the_programs_are_the_overrides_else_the_installed_ones`,
  `the_core_runs_in_the_service_beside_the_app_unless_told_otherwise` and
  `a_packaged_build_never_looks_in_the_build_folder`
