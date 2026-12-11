# 0350. Every request of the core goes through an Http, which sends through its host's transport when there is one

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A simulated core (a simulated Lichess, say) must never reach the real network, and a test must
decide when and how each request is answered, on the paused clock, the same way every run. A
client of its own anywhere in the core would reach the real network from a simulated core. A
body read whole without a limit (`text()`, `bytes()`, `json()` on a response) lets a server, or
anything posing as one, make the core hold gigabytes. A failed request's URL query can hold a
login, and its message may be shown to a person.

## Decision
Every HTTP request the core makes goes through an `Http`. It sends with reqwest, or, when the
host gives one (`Host::transport`), through that `Transport`, so requests never leave the
process. Requests are still built with reqwest (`Http::get`, `post`, `head`), so every header,
body and query is written one way; only sending changes. An answer is a reqwest `Response`
either way: a transport's answer is made from an `http::Response` (`answer`), so reading its
status, headers and body does not change, and a status or header HTTP has no place for is the
transport's error.

An `Http` is given its deadlines in `Http::build` (`timeout` for a whole request, `silence`
between a body's chunks, reqwest's `read_timeout`), not on the reqwest builder, so a
transport's answers are held to them too: a request's own timeout or the client's cuts a
transport's answer off, and a transport's body is cut short once it sends nothing for `silence`
(`quiet_ends`), as reqwest cuts a socket's. `Http::direct` (no host, no transport) is for tests
only.

Every body the core reads whole is read with `read_bounded`, which gives `None` once the body
passes its limit, without reading the rest; the Lichess client has its own bounded reader
(`read_text` with a limit), and streams are read line by line.

`NetError::without_query` drops a failed request's URL query before it is shown, and
`NetError::without_url` its whole URL.

## Consequences
Tests in `net.rs` scan the core's sources: no source outside `net.rs` names `reqwest::Client`,
`Http::direct(` or `Http::from(`, and none reads a body with `.text().await`, `.bytes().await`,
`.json().await` or `.json::<`. A new deadline belongs in `Http::build`, or a simulated core runs
without it. A new way to read a body whole needs a limit.

## Where
- `crates/kchess-core-base/src/net.rs`: `Http`, `Http::build`, `Http::direct`, `Transport`, `Route`, `answer`, `quiet_ends`, `read_bounded`, `NetError::without_query`
- `crates/kchess-core-base/src/host.rs`: `Host::transport`
