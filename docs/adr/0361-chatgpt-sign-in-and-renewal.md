# 0361. ChatGPT sign-in follows OpenAI's agent registration, and a token renewal always ends with its save

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess uses a person's ChatGPT plan through Sign in with ChatGPT's open-source flow. Facts about
OpenAI the code cannot show:

- The first sign-in registers KChess as an agent (`dynamic_agent_client`, with the name
  `AGENT_NAME`) for the redirect port 1455; later sign-ins, which carry the registered client id,
  may use any port.
- `ext_agent_host_id` must be a UUIDv4 URI (`urn:uuid:…`): OpenAI refused a bare random string
  with `invalid_authorize_request`.
- The ID token comes straight from the token endpoint over TLS, so OpenID Connect Core 3.1.3.7
  lets its signature go unchecked; its claims still tie it to this sign-in.
- Refresh tokens rotate, and OpenAI rotates one as it answers: two refreshes at once burn the
  sign-in, and an answer left unread leaves the profile a refresh token that no longer works.

## Decision
- The host id is made once per profile by `new_host_id` and kept; `valid_host_id` replaces one
  of any other form. The callback listens on `FIRST_PORT` first; under test (an `origin` given)
  it takes any free port, so test runs side by side do not fight over it.
- `check_id_token` checks issuer, audience, expiry, nonce and subject, not the signature.
- `Tokens` is what is sealed in the credential store; `expires_at` is milliseconds since the
  epoch, and a token is renewed `REFRESH_MARGIN_MS` before it runs out. Its `Debug` never shows
  the tokens.
- `Ai::refreshing` is one lock every renewal and sign-in takes; its value counts disconnects, so a
  sign-in started before a disconnect does not connect again after it. `Ai::refresh` is called
  with that lock held, and the caller saves the whole result together.
- A renewal runs through `Ai::renew` on its own task in `Ai::renewals`, and its token request
  (`Ai::token` with `outlives_close`) reads the answer within `ANSWER_TIMEOUT` even while the core
  closes. `Ai::close_renewals` stops new renewals; `Core::shutdown` waits for the started ones
  before it closes the keychain and the database. A renewal asked for after the close waited
  would send its request and lose the answer, so `renew` returns `None` then.

## Consequences
A change to sign-in must keep the first-registration port and the host id form OpenAI accepts.
A change to renewal must keep one renewal at a time, never drop a token answer unsaved, and keep
the close waiting for renewals; the close can take up to `ANSWER_TIMEOUT` longer when one is in
flight.

## Where
- `crates/kchess-core/src/ai.rs`: `FIRST_PORT`, `AGENT_NAME`, `new_host_id`, `valid_host_id`, `Tokens`, `check_id_token`, `Ai::refreshing`, `Ai::renewals`, `Ai::renew`, `Ai::close_renewals`, `Ai::token`, `Ai::refresh`, tests `a_host_id_is_a_uuid_uri`, `no_renewal_starts_once_the_core_closes`
- `crates/kchess-core/src/facade.rs`: `shutdown`
- `crates/kchess-core/src/facade/ai.rs`: `ai_access`, `ai_sign_in`, `Renewal`, `Renewal::run` (the
  renewal and its save run together on their own task, holding `Ai::refreshing` until saved, so a
  caller that goes away, such as a closed window, cannot leave the profile a used-up refresh
  token; a sign-in OpenAI ended is forgotten by saving the connection without its tokens)
- `crates/kchess-core-lichess/src/lichess/oauth.rs`: `Callback::client_id` (the client id a
  registering sign-in was issued)
