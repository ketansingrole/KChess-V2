# 0722. The reentrant-update lint ignores async closures and blocks inside an update

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
An entity's `update` closure runs while the entity is borrowed, so a second `update` of the same
entity inside it panics. An async closure or async block inside it runs after the update returns,
so the borrow is gone by then. Receivers are compared as written: `self.x` is the same entity only
when spelled the same way, and a closure's own `this` is never the outer receiver's name.

## Decision
`SameUpdate` visits closures only when they are not async, does not enter async blocks, and matches
an inner update only when its receiver text equals the outer one.

## Consequences
A change to the lint must keep async closures and blocks unreported, or it flags code that is
sound; it must keep the textual receiver match, or `this` aliases cause false reports.

## Where
- `tooling/xtask/src/gpui_lints/updates.rs`: `SameUpdate`
