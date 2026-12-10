# 0169. Settings keeps only the latest answer to its storage size and engine reads

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Settings asks the core for the disk's free space, the profile's size, what the Electron app left
in the profile and the engine it finds. The core answers these reads in any order. Sizes read
before Clean up, answered after the read Clean up started, brought the removed files back on
screen; an engine read from before a new engine path was chosen showed the engine it replaced.

## Decision
Each kind of read starts a new epoch (`crate::loading::Epoch`): `size_reads` for the sizes,
`engine_reads` for the engine. An answer is applied only while its read is still the current one,
and the task of the latest read is held so an earlier one is dropped.

## Consequences
A new read of the sizes or the engine must start its epoch and check `is_current` before it
writes; one that writes without it can show a state from before the last change.

## Where
- `crates/kchess-page-settings/src/lib.rs`: `SettingsPage::size_reads`, `SettingsPage::engine_reads`
- `crates/kchess-page-settings/src/storage.rs`: `refresh_free_space`
- `crates/kchess-page-settings/src/engine.rs`: `refresh_engine`, `set_engine_path`
