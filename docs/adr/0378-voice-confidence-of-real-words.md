# 0378. A phrase's confidence is the average over its real words, noise markers left out

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The recognizer marks noise as `[unk]` words, usually with low confidence, which would sink a
clearly heard command. A grammar holding homophones splits a word's confidence between them even
when it was heard perfectly, so one word's confidence understates it.

## Decision
`heard_of` drops `NOISE_MARKER` words from the phrase's text and words, and averages the
confidence of the words that remain. A phrase with no real words, or below `CLEAR_CONFIDENCE`
(0.6), is `unclear`; a phrase that is only noise is emitted as `VoiceEvent::Missed`.

## Consequences
Readers of `Heard::unclear` (`crates/kchess-ui-audio/src/voice/moves.rs`) ask for confirmation
rather than act on an unclear phrase. Changing the averaging or the threshold changes which
commands play at once.

## Where
- `crates/kchess-ui-audio/src/voice/mod.rs`: `heard_of`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Heard`
