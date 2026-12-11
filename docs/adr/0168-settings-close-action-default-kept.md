# 0168. Choosing the platform's own close action keeps the setting at Default

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
What closing the window does by default differs by platform: macOS keeps running, the others quit
(`kchess_ui_app::background::chosen`). Settings shows the choice as Keep running or Quit, with a
reset when it differs from the default.

## Decision
When the player chooses the value the platform takes by default, Settings stores
`CloseAction::Default`, not that value.

## Consequences
The setting keeps following the platform, and choosing the default shows no reset. Storing the
explicit value instead would pin it and show a reset.

## Where
- `crates/kchess-page-settings/src/lib.rs`: `SettingsPage::background`
- `crates/kchess-ui-app/src/background.rs`: `chosen`
- `crates/kchess-contracts/src/types/settings.rs`: `CloseAction`
