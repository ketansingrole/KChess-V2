# 0353. Every library root the app or a program is built from warns of an unreachable `pub`

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A crate's `pub` items are its interface to other crates, but nothing stopped a crate marking
internal items `pub`. Measured before this rule: `kchess-core-gamedb` exported 192 items where
other crates named 66, and the Practice page exported 179 items where the app named about 23.

## Decision
Every headless library's root (`crates/<name>/src/lib.rs`), and the root of every UI crate, page
and app-only library (`Role::Ui`, `Role::Page`, `Role::AppLibrary`), carries
`#![warn(unreachable_pub)]`, which CI's `-D warnings` turns into a failure. Tests in
`tooling/xtask/src/members.rs` hold every such root to it.

## Consequences
Each of these crates exports only what another crate names; an item made `pub` for no other crate
fails CI. A new crate's root needs the attribute, or the tests name it.

## Where
- `tooling/xtask/src/members.rs`: `every_headless_library_root_warns_of_unreachable_pub`
- `tooling/xtask/src/members.rs`: `every_ui_page_and_app_library_root_warns_of_unreachable_pub`
