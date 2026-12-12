# 0176. State several clients change is changed under one lock, and a client is asked only what it can answer

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
One core serves several clients at once: windows of the app, the command line, socket clients of
the shared service. Changes they share read a value, wait, and write it back, and two at once lose
one: two edits of the Lichess engine provider's saved registration each read the record, waited on
Lichess and saved it again, and one engine and its secret were lost. Two windows saving settings
interleave the same way. A computer has one microphone. A client that joins must learn which window
alerts the person without missing a change reported while it joins. An embedded frontend may not be
able to answer every host request: an embedded command line has no window to focus. Until
2026-11-11 an embedded core sent every host request to its frontend whatever the frontend
declared, so an embedded command line was asked to focus a window it does not have; an embedded
frontend now declares its capabilities in its `hello` over the pipe and hears only what it said
it can answer, as the shared core's clients do.

## Decision
- `Core::provider_edits` is held across each change to the provider's saved registration.
- `Core::settings_writes` is held while settings are read, merged and written.
- `Core::voice_owner` names the one client listening and is held across each recognizer call, so a
  change of owner and the session it starts or ends happen together.
- The client that starts listening last takes the microphone (`voice_start`). Audio or a finish
  from any other client is refused (`ELSEWHERE`), and its stop leaves the owner listening
  (`voice_stop`).
- When a client goes away, `Core::release_voice` stops its session only if it still owns voice
  input, checked under the lock in a spawned task, so a client that started listening meanwhile
  keeps its session. Most clients never listen, so when the lock is free and names another owner
  no task is spawned.
- `voice_model_delete` is refused while anyone listens (`MODEL_IN_USE`) and holds the lock until
  the model is gone, so no client starts listening on a model being removed.
- `Core::alert_reports` is held while the alert owner is reported (`report_alert_owner`) and while
  a joining client queues its first `alerts:owner` event (`with_alert_owner`), before it receives
  any other event.
- The embedding frontend declares what it can answer (`Core::embedded_by`); host requests it
  cannot answer are refused rather than sent to it.

## Consequences
A new edit of the provider's registration, of settings or of voice input takes its lock. A client
that joins must go through `with_alert_owner`.

## Where
- `crates/kchess-core/src/core.rs`: `Core::provider_edits`, `Core::settings_writes`, `Core::voice_owner`, `Core::report_alert_owner`, `Core::with_alert_owner`, `Core::embedded_by`
- `crates/kchess-core/src/facade/lichess_engines.rs`
- `crates/kchess-core/src/facade/settings.rs`
- `crates/kchess-core/src/facade/voice.rs`: `Core::release_voice`, `voice_start`, `voice_stop`,
  `voice_model_delete`
- `crates/kchess-service/src/embedded.rs`: `an_embedded_core_asks_only_what_its_frontend_can_answer`
