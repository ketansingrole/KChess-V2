# 0163. Joined tournaments belong to an account, and a signed-out account's are forgotten

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess remembers the tournaments joined from it so it can reopen their event streams. Memberships
were once keyed without the account: viewing an arena as Bob (not in it) forgot Alice's
membership, and Bob joining the same event replaced hers. An account that has signed out must not
reopen event streams for its tournaments.

## Decision
A membership is keyed by system, event id and account (`JoinedTournament::joined_by`, case
insensitive): the same event joined by another account is another entry. `forget_tournament`
forgets one account's membership, or every account's when the event ended. Signing out calls
`forget_tournaments_of` for the accounts removed.

## Consequences
A change to the stored entry must keep the account in its key, and sign-out must keep forgetting.

## Where
- `crates/kchess-core-store/src/store/library.rs`: `remember_tournament`, `forget_tournament`, `forget_tournaments_of`
- `crates/kchess-core/src/facade.rs`: `forget_tournaments_of`, `Core::end_account_work`
- `crates/kchess-core/tests/core/facade_accounts.rs`:
  `signing_out_or_removing_an_account_forgets_the_tournaments_it_joined`
