# 0629. The ChatGPT connection is changed on the copy stored now, under the renewal lock, and an unreadable one is never written over

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The ChatGPT connection (sign-in tokens, the registered client, the chosen model and effort) is one
document in the profile, written by a sign-in, a token renewal, a change of options and an
explanation that finds the plan refuses an effort. A sign-in takes minutes in the browser, and an
explanation can run while a renewal replaces the tokens. A copy read before either may hold
tokens a refresh has since replaced, or miss a model or effort chosen meanwhile in this window or
another. A document this release cannot read (damaged, or written by another release) would be
lost if a default were saved over it.

## Decision
- `Core::ai_connection` reads no document as the default, and one it cannot parse as an error
  (`UNREADABLE`), so no write starts from a default over it.
- Every write after waiting re-reads the connection under `Ai::refreshing` and changes only its
  own fields: `ai_sign_in` merges the new tokens, client and email into the connection as saved
  now; `refuse_ai_effort` marks the effort refused only while the model and effort stored are
  still the ones that were refused, so one chosen since is not marked; `ai_set_options` clears the
  refusal only when the model or effort changes.

## Consequences
A new write to the connection takes the lock and starts from a fresh read, never from a copy held
across an await. A profile with an unreadable connection cannot use AI features until it is
disconnected or repaired, rather than losing it silently.

## Where
- `crates/kchess-core/src/facade/ai.rs`: `Connection`, `Core::ai_connection`, `Core::ai_sign_in`, `Core::refuse_ai_effort`, `Core::ai_answer`, `AiApi::ai_set_options` for `Core`
