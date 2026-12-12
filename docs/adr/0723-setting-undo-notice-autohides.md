# 0723. A setting's Undo notice hides on its own

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A deletion's Undo notice stays until dismissed because the deleted thing is gone once it leaves. A
changed setting is not lost: it stays where it can be changed back.

## Decision
`offer` shows the setting notice with `autohide(true)`, as other notices do, with Undo as its
action.

## Consequences
Do not make setting notices sticky to match deletion notices.

## Where
- `crates/kchess-ui-app/src/setting_notice.rs`: `offer`
