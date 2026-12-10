# 0305. The voice board's tests run against a scripted core

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Every phrase a voice board hears is saved to the voice history through the core. The history's
saves run on the main thread; with a real core, its thread would still hold those saves when
the test ends.

## Decision
The voice board's test starts a scripted core (`kchess_ui_app::scripted::start`), which answers
`SaveVoiceAttempt` on the test's own executor, runs the executor until parked, and then checks
that the board's phrases were saved.

## Consequences
A test that drives a voice board must script `SaveVoiceAttempt` and let the executor settle
before it ends; it cannot use a real core without leaving saves in flight.

## Where
- `crates/kchess-ui-audio/src/voice/moves.rs`: `tests::a_board_acts_only_on_its_own_clear_phrases`
- `crates/kchess-ui-app/src/scripted.rs`: `start`
