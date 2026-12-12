# 0556. A page's test module imports the page's items by name, not with `super::*`

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A page crate's root module glob-imports GPUI Kit (`use gpui_kit::*`), and GPUI exports a `test`
attribute of its own. A test module that brought in its parent with `use super::*` would bring
that `test` in too, beside the built-in one.

## Decision
The settings page's test module names what it takes from the page (`use super::{Section,
SettingsPage}`) and marks GPUI tests with the full path, `#[gpui_kit::test]`.

## Consequences
Each item a test needs from the page is listed in the import. Changing it to `use super::*`
brings GPUI's `test` attribute into the test module.

## Where
- `crates/kchess-page-settings/src/tests.rs`: the module's imports
- `crates/kchess-page-settings/src/lib.rs`: `use gpui_kit::*`
