# 0280. Lichess requests name KChess and ask for JSON, and a redirect to a web page is a failure

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess answers some requests with its website instead of the API. A request that names no
program in its `User-Agent` gets a 403 page. A form post without `Accept: application/json`
(`/api/import` among them) is answered with a redirect to a web page. Some requests made without
an account (a game export) are redirected to a web page too, which arrives with a success status
and would otherwise reach the caller as if it were the data asked for.

## Decision
- Every Lichess HTTP client is built by `http_client_builder`, which sets
  `kchess_contracts::USER_AGENT`.
- `Request::form` and `Request::json` ask for `application/json` unless the caller already chose
  another `Accept`.
- `Request::text_with` treats a successful answer whose final URL path differs from the one asked
  for and whose content type is `text/html` as a failed answer (`unexpected page response`),
  logged and worded like any other.

## Consequences
A new client for a Lichess origin must start from `http_client_builder`. A new form or JSON
endpoint keeps the JSON `Accept`. A reader that must follow a redirect to HTML cannot use
`read_text`.

## Where
- `crates/kchess-core-lichess/src/lichess/client.rs`: `http_client_builder`, `Request::form`, `Request::json`, `Request::text_with`
- `crates/kchess-contracts/src/lib.rs`: `USER_AGENT`
