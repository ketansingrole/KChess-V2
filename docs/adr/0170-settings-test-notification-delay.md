# 0170. A test notification is sent five seconds after it is asked for

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
macOS shows no notification banner for the app in front. A test sent at once from Settings would
show nothing on macOS while KChess is the app the player is using.

## Decision
Send test counts down five seconds, saying so, before it announces the test notification, so there
is time to switch to another app. Its outcome (shown in KChess, sent to the system, or why not) is
then shown beside the button.

## Consequences
Removing the delay makes the test show nothing on macOS. The row's text ("Sends a sample in 5
seconds") must follow the delay.

## Where
- `crates/kchess-page-settings/src/lib.rs`: `SettingsPage::send_test`
