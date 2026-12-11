# 0175. Core calls start one at a time in the order they came, after the import, and a panic is an answer

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Every frontend (a window, the command line, a socket client of the shared service) reaches the
core through one `call`. Callers expect a call made after another to see its effect: a write must
have joined the store's queue, a stop must have stopped. Several things break that or worse:

- A call that waits on the import of an earlier release's profile, with others waiting beside it,
  could otherwise start in any order once the import ends.
- The store must not be read before that import has run, and an import restarted after its first
  caller went away must not run twice at once.
- A call that panics would leave its caller waiting forever: a socket client's call has no
  deadline.
- `close` must wait for every call and background task that started, or they outlive the database
  and the profile's lock. A host reply arriving after close would restart the stopped services.
- The method table (`core_api::dispatch`) is one future too large to lay out on a tokio worker's
  stack.

The profile's import runs on its own task because a caller cancelled during a keychain prompt
(its window closed) once stopped it after the accounts were committed and before their logins
were, and the import, no longer pending, never ran again.

## Decision
`Core::in_turn` registers the call on `tracker` before it checks `closed`, then takes `turns`, a
first-come, first-served lock, runs `ensure_migrated` (which holds `migrating` while the import runs
on its own task), starts the background work on the first call, and polls the method once before
it lets the next call's turn begin; the rest of the method runs concurrently. `call_unscoped` boxes
the dispatch future. `caught_as` turns a panic into an error naming the method (the panic hook has
logged where). `Core::host_reply` refuses once the core is closed. `Core::start` runs on the first
call, which is always inside a runtime, and starts the alert watches on `tracker` and the background
work in `scope`, so closing stops them and waits for them before the database and the profile are
let go.

In the generated `runs` functions each method's own future is boxed (`Box::pin`), since the futures of all the methods together would make the dispatch too large for a worker's stack. A typed call (`CoreCall::run`) writes its arguments (`CoreCall::checked`) before its future starts, so the future holds the checked arguments, not the call.

## Consequences
A method must take effect up to its first await: work that must be ordered before the next call
cannot be deferred to a spawned task. A new background task belongs on `tracker` or in `scope`.
Removing the box around the dispatch future can overflow a worker's stack.

Removing the box in `runs`, or moving the argument writing inside the typed call's future, grows every method's future and can overflow a worker's stack.

## Where
- `crates/kchess-core/src/core.rs`: `Core::call_as`, `Core::call_unscoped`, `Core::in_turn`, `Core::host_reply`, `Core::start`, `caught_as`, `Core::turns`, `Core::tracker`, `Core::scope`, `Core::migrating`
- `crates/kchess-core/src/facade.rs`: `Core::close`, `Core::ensure_migrated`, `Migration::run`
- `crates/kchess-contracts/src/api.rs`: `core_api`
- `crates/kchess-core/tests/core/store_import.rs`:
  `the_first_call_finds_an_earlier_releases_games_whatever_it_is` (2026-11-11: `insights`, opened
  first, ran before the import and found no games)
- `crates/kchess-core/tests/core/core_migration.rs`:
  `an_import_whose_first_call_is_cancelled_still_seals_the_logins` (2026-11-15: the first call
  ran the import itself, so a call cancelled while the keychain was asked stopped the import after
  Carol was committed as connected and before her login was; she stayed connected without one, and
  the import never ran again)
