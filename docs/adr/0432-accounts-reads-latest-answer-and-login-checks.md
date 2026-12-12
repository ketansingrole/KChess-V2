# 0432. The accounts show only their latest reads, ask Lichess about logins at start and on connect, and count syncs apart from actions

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`Accounts` holds what the core says of the accounts, and several of its reads can be in flight
at once, answered by the core on its own threads in any order.

- The login checks (`loginChecks`) and each connected account's details (its kid mode,
  `AccountKid`) ask Lichess, so they are not read on every refresh. The check at start ran before
  the first accounts read had answered and found no account, so no account's kid mode was read
  until another was connected.
- The check at start could answer after the one a connect asked for: the login just connected
  again was then still shown as lacking its permission.
- A details read asked before a kid mode write (`set_kid`), or an earlier write, answering after
  it put back the mode the write changed.
- The `usage` reads, a sync's among them, are not part of `Reads`. A sync's read arriving after a
  later one (another window's sync, Sync all's Chess.com one) showed less downloaded than the
  account had.
- A game sync takes minutes on a big account. The core runs one sync per account at a time and
  joins a second sync of the same account to the running one
  (`crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `sync_account`).
- `kchess-ui-app` cannot reach what the app does when accounts change: telling the online state
  an account connected, letting the pages forget a signed-out account (the puzzles' chosen
  account), and starting the pages afresh.

## Decision
- The login checks are read once at start and after each connect (`Accounts::check_logins`),
  and the connected accounts' details with them. `details_asked` keeps the accounts, in lower
  case, asked about since the last check; an account first known from a later accounts read is
  asked about then (`read_new_details`), as part of that check.
- A failed login check keeps the checks already known and is logged; each feature still asks to
  reconnect when Lichess refuses it.
- `login_reads` is an `Epoch` over the login checks and the details read with them: only the
  latest check's answers count.
- `kid_writes` holds an `Epoch` per account, by its name in lower case: a details answer asked
  before the latest write keeps the mode that write set.
- `usage_reads` is an `Epoch` over every `usage` read: only the latest one's answer is shown.
- Game syncs are counted in `syncs`, apart from `busy` (an account action: connecting,
  following, importing, signing out or removing), so syncs run beside the actions;
  `Accounts::working` is either.
- The app sets `AccountHooks` as a global; until it does, nothing else happens. Its
  `signed_out` hook is told whether any account is left.

## Consequences
A new read of the login checks, details, or usage must start its `Epoch` and check it on
answering, or an older answer can overwrite a newer one. Kid mode stays unknown for a login
without the permission. A change to the core that stopped joining syncs of one account would
let two run at once from this entity.

## Where
- `crates/kchess-ui-app/src/accounts/mod.rs`: `Accounts` (`login_checks`, `details`,
  `details_asked`, `busy`, `syncs`, `usage_reads`, `login_reads`, `kid_writes`), `AccountHooks`
- `crates/kchess-ui-app/src/accounts/details.rs`: `Accounts::check_logins`, `read_new_details`,
  `read_details_of`, `set_kid`
- `crates/kchess-ui-app/src/accounts/usage.rs`
- `crates/kchess-ui-app/src/accounts/syncs.rs`
- `crates/kchess-ui-app/src/accounts/login.rs`
